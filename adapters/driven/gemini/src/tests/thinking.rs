use std::{sync::Arc, time::Duration};

use domain::{ApiKey, Cost};
use fakes::MemoryKeys;
use ports::{
    contract::Reply,
    driven::{KeyStore, ThinkError, Thinker},
    thinking::{
        Charge, Field, ModelTurn, Shape, Stop, ThinkRequest, Tool, ToolCall, ToolResult, Turn,
        Value,
    },
};
use serde_json::{Value as Json, json};

use super::KEY;
use crate::{
    GeminiThinker, provider,
    stand_in::{Answer, StandIn, calls, says, thinking_reply},
};

fn thinker(url: &str) -> GeminiThinker {
    let keys = MemoryKeys::default();
    keys.save(&provider(), &ApiKey::parse(KEY).unwrap())
        .unwrap();
    GeminiThinker::new(Arc::new(keys)).at(url)
}

fn request(turns: Vec<Turn>) -> ThinkRequest {
    ThinkRequest {
        instructions: "You count birds.".into(),
        tools: vec![Tool {
            name: "count",
            about: "Writes down.",
            input: vec![
                Field {
                    name: "birds",
                    about: "Each kind.",
                    shape: Shape::List(Box::new(Shape::OneOf(vec!["owl", "wren"]))),
                    required: true,
                },
                Field {
                    name: "number",
                    about: "How many.",
                    shape: Shape::Whole,
                    required: false,
                },
            ],
        }],
        turns,
        most_output: 1_000,
    }
}

fn question() -> ThinkRequest {
    request(vec![Turn::Person("How many?".into())])
}

fn json(value: &Value) -> Json {
    match value {
        Value::Nothing => Json::Null,
        Value::Truth(truth) => json!(truth),
        Value::Number(number) => json!(*number as i64),
        Value::Text(text) => json!(text),
        Value::List(items) => items.iter().map(json).collect(),
        Value::Fields(fields) => fields.iter().map(|(n, v)| (n.clone(), json(v))).collect(),
    }
}

/// In the shapes that Google documents.
fn answer(reply: Reply) -> Answer {
    let failed = |code: &str| {
        let error = json!({"error": {"code": code, "message": "Some detail."}});
        Answer::Reply(400, error.to_string())
    };
    match reply {
        Reply::Says(text) => Answer::Reply(200, says(&text)),
        Reply::Calls(wanted) => {
            let wanted: Vec<_> = wanted
                .iter()
                .map(|c: &ToolCall| (c.id.as_str(), c.name.as_str(), json(&c.input)))
                .collect();
            Answer::Reply(200, calls(&wanted))
        }
        Reply::CutOff => {
            let half =
                json!({"type": "function_call", "id": "x", "name": "count", "arguments": {}});
            Answer::Reply(200, thinking_reply("incomplete", vec![half]))
        }
        Reply::Refuses => failed("prohibited_content"),
        Reply::BadCall => failed("malformed_function_call"),
        Reply::Lost => Answer::HangUp,
    }
}

#[test]
fn the_gemini_thinker_meets_the_contract() {
    ports::contract::thinker(&|replies| {
        let mut replies = replies.into_iter();
        let server = StandIn::answering(move |_| answer(replies.next().expect("no more")));
        Box::new(thinker(server.url()))
    });
}

#[test]
fn sends_the_documented_shape_and_returns_each_turn_whole() {
    let input = json!({"birds": ["owl"], "number": 2});
    let server = StandIn::start(Answer::Reply(
        200,
        calls(&[("id-1", "count", input.clone())]),
    ));
    let thinker = thinker(server.url());
    let mut request = question();
    let thought = thinker.think(&request).unwrap();
    // 500 in at the price of kept tokens, and 1,000 out, rounded up.
    assert_eq!(thought.charge, Charge::Money(Cost::micros(938 + 7_500)));
    request.turns.push(Turn::Model(thought.turn));
    request.turns.push(Turn::Results(vec![ToolResult {
        call: "id-1".into(),
        name: "count".into(),
        text: "no room".into(),
        failed: true,
    }]));
    thinker.think(&request).unwrap();

    let received = server.received();
    let head = received[0].head.to_lowercase();
    assert!(head.starts_with("post /v1beta/interactions http/1.1\r\n"));
    assert!(head.contains(&format!("x-goog-api-key: {KEY}\r\n")));
    let asked = json!({"type": "user_input", "content": [{"type": "text", "text": "How many?"}]});
    let tools = json!([{
        "type": "function",
        "name": "count",
        "description": "Writes down.",
        "parameters": {
            "type": "object",
            "properties": {
                "birds": {
                    "type": "array",
                    "items": {"type": "string", "enum": ["owl", "wren"]},
                    "description": "Each kind.",
                },
                "number": {"type": "integer", "description": "How many."},
            },
            "required": ["birds"],
        },
    }]);
    assert_eq!(
        received[0].body,
        json!({
            "model": "gemini-4-hydrogen",
            "system_instruction": "You count birds.",
            "input": [asked],
            "tools": tools,
            "generation_config": {"thinking_level": "medium", "max_output_tokens": 1000},
            "store": false,
        })
    );
    assert_eq!(
        received[1].body["input"],
        json!([
            asked,
            {"type": "thought", "signature": "c2lnbmVk+/="},
            {"type": "function_call", "id": "id-1", "name": "count", "arguments": input},
            {
                "type": "function_result",
                "call_id": "id-1",
                "name": "count",
                "result": [{"type": "text", "text": "no room"}],
                "is_error": true,
            },
        ])
    );
}

fn micros(thinker: &GeminiThinker, request: &ThinkRequest) -> u64 {
    match thinker.most(request) {
        Charge::Money(cost) => cost.as_micros(),
        Charge::Plan => panic!("Gemini is paid by the token"),
    }
}

#[test]
fn the_most_grows_with_everything_that_is_sent() {
    let thinker = thinker("http://127.0.0.1:1");
    let small = question();
    // At least every byte as a token, and all of the room for the answer.
    let most = micros(&thinker, &small);
    assert!(most > 7_500, "{most}");
    let mut long = small.clone();
    long.turns.push(Turn::Model(ModelTurn {
        text: String::new(),
        calls: Vec::new(),
        original: json!([{"type": "thought", "signature": "x".repeat(100_000)}]).to_string(),
    }));
    assert!(micros(&thinker, &long) >= most + 187_500);
    let mut wordy = small;
    wordy.most_output = 2_000;
    assert_eq!(micros(&thinker, &wordy), most + 7_500);
}

#[test]
fn the_cost_never_comes_out_too_low() {
    let reply = |usage: Json| {
        let mut reply: Json = serde_json::from_str(&says("Two.")).unwrap();
        reply["usage"] = usage;
        let server = StandIn::start(Answer::Reply(200, reply.to_string()));
        let thinker = thinker(server.url());
        let cost = thinker.think(&question()).unwrap().charge;
        (cost, thinker.most(&question()))
    };
    // Cached tokens are cheaper.
    let usage = json!({"total_input_tokens": 1000, "total_output_tokens": 100,
        "total_thought_tokens": 300, "total_cached_tokens": 800, "total_tokens": 1400});
    assert_eq!(
        reply(usage).0,
        Charge::Money(Cost::micros(375 + 60 + 3_000))
    );
    // Tokens that only the total knows of count as input.
    let usage =
        json!({"total_input_tokens": 100, "total_output_tokens": 100, "total_tokens": 1100});
    assert_eq!(reply(usage).0, Charge::Money(Cost::micros(1_875 + 750)));
    for unknown in [json!(null), json!({}), json!({"total_output_tokens": null})] {
        let (cost, most) = reply(unknown);
        assert_eq!(cost, most);
    }
}

#[test]
fn failures_say_whether_they_may_have_been_charged() {
    let error = |answer| {
        let server = StandIn::start(answer);
        let thinker = thinker(server.url()).waiting(Duration::from_millis(500));
        let error = thinker.think(&question()).unwrap_err();
        assert_eq!(server.received().len(), 1, "tried again: {error}");
        assert!(!error.to_string().contains(KEY), "{error}");
        error
    };
    let fault = |code: &str| {
        let error = json!({"code": code, "message": format!("key {KEY}")});
        json!({"error": error}).to_string()
    };
    for (status, code, expected) in [
        (401, "authentication", "rejected the API key"),
        (429, "quota_exceeded", "quota for today"),
        (503, "service_unavailable", "too busy"),
    ] {
        let error = error(Answer::Reply(status, fault(code)));
        assert!(matches!(error, ThinkError::Free(_)), "{error}");
        assert!(error.to_string().contains(expected), "{error}");
    }
    for answer in [
        Answer::HangUp,
        Answer::Silence,
        Answer::Reply(200, "not json".into()),
        Answer::Reply(200, r#"{"status": "failed"}"#.into()),
    ] {
        let error = error(answer);
        assert!(matches!(error, ThinkError::MaybeCharged(_)), "{error}");
        let said = error.to_string();
        assert!(said.contains("may have been charged"), "{said}");
        assert!(!said.contains("picture"), "{said}");
    }
}

#[test]
fn a_call_without_a_name_is_a_bad_call() {
    let nameless = json!({"type": "function_call", "id": "x", "arguments": {}});
    let reply = thinking_reply("requires_action", vec![nameless]);
    let server = StandIn::start(Answer::Reply(200, reply));
    let thought = thinker(server.url()).think(&question()).unwrap();
    assert!(matches!(thought.stop, Stop::BadCall(_)));
}

#[test]
fn without_a_key_nothing_is_sent() {
    let server = StandIn::start(Answer::HangUp);
    let thinker = GeminiThinker::new(Arc::new(MemoryKeys::default())).at(server.url());
    let error = thinker.ready().unwrap_err().to_string();
    assert!(error.contains("no Gemini API key"), "{error}");
    let error = thinker.think(&question()).unwrap_err();
    assert!(matches!(error, ThinkError::Free(_)), "{error}");
    assert!(server.received().is_empty());
}
