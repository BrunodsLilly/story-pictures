use std::{sync::Arc, time::Duration};

use domain::{ApiKey, Cost};
use fakes::MemoryKeys;
use https::stand_in::{nobody, streamed, written};
use ports::{
    contract::Reply,
    driven::{KeyStore, ThinkError, Thinker},
    thinking::{Charge, Field, ModelTurn, Shape, Stop, ThinkRequest, Tool, ToolResult, Turn},
};
use serde_json::{Value as Json, json};

use crate::{
    ANTHROPIC, ClaudeThinker,
    stand_in::{Answer, StandIn, call, calls, events, reply, says},
};

const KEY: &str = "test-key-123";

fn thinker(url: &str) -> ClaudeThinker {
    let keys = MemoryKeys::default();
    keys.save(&ANTHROPIC.provider(), &ApiKey::parse(KEY).unwrap())
        .unwrap();
    ClaudeThinker::new(Arc::new(keys)).at(url)
}

fn question() -> ThinkRequest {
    ThinkRequest {
        instructions: "You count birds.".into(),
        tools: vec![Tool {
            name: "count",
            about: "Writes down.",
            input: vec![Field {
                name: "number",
                about: "How many.",
                shape: Shape::Whole,
                required: true,
            }],
        }],
        turns: vec![Turn::Person("How many?".into())],
        most_output: 1_000,
    }
}

fn result(call: &str, text: &str, failed: bool) -> ToolResult {
    ToolResult {
        call: call.into(),
        name: "count".into(),
        text: text.into(),
        failed,
    }
}

/// In the shapes that Anthropic documents.
fn answer(wanted: Reply) -> Answer {
    let half = || call("x", "count", r#"{"number": 1, "no"#);
    let stream = match wanted {
        Reply::Says(text) => says(&text),
        Reply::Calls(wanted) => {
            let wanted: Vec<_> = wanted
                .iter()
                .map(|c| (c.id.as_str(), c.name.as_str(), written(&c.input)))
                .collect();
            calls(&wanted)
        }
        Reply::CutOff => reply("max_tokens", &[half()]),
        Reply::Refuses => {
            let mut events = events("refusal", &[]);
            events[5]["delta"]["stop_details"] =
                json!({"type": "refusal", "category": "bio", "explanation": "Too wild."});
            streamed(&events)
        }
        Reply::BadCall => reply("tool_use", &[half()]),
        Reply::Lost => return Answer::HangUp,
    };
    Answer::Reply(200, stream)
}

fn answering(wanted: Reply) -> StandIn {
    StandIn::start(answer(wanted))
}

#[test]
fn the_claude_thinker_meets_the_contract() {
    ports::contract::thinker(&|replies| {
        let mut replies = replies.into_iter();
        let server = StandIn::answering(move |_| answer(replies.next().expect("no more")));
        Box::new(thinker(server.url()))
    });
}

#[test]
fn sends_the_documented_shape_and_returns_each_turn_whole() {
    let input = json!({"number": 2});
    let server = StandIn::start(Answer::Reply(
        200,
        calls(&[
            ("id-1", "count", input.clone()),
            ("id-2", "count", json!({})),
        ]),
    ));
    let thinker = thinker(server.url());
    let mut request = question();
    let thought = thinker.think(&request).unwrap();
    // 100 in, 400 that it keeps, and 1,000 out.
    let cost = Cost::micros(400 + 2_000 + 20_000);
    assert_eq!(thought.charge, Charge::Money(cost));
    request.turns.push(Turn::Model(thought.turn));
    request.turns.push(Turn::Results(vec![
        result("id-1", "no room", true),
        result("id-2", "fine", false),
    ]));
    request.turns.push(Turn::Person("Go on.".into()));
    request.turns.push(Turn::Person("Please.".into()));
    thinker.think(&request).unwrap();

    let received = server.received();
    let head = received[0].head.to_lowercase();
    assert!(head.starts_with("post /v1/messages http/1.1\r\n"));
    assert!(head.contains(&format!("x-api-key: {KEY}\r\n")));
    assert!(head.contains("anthropic-version: 2026-10-21\r\n"));
    let text = |text: &str| json!({"type": "text", "text": text});
    let asked = json!({"role": "user", "content": [text("How many?")]});
    assert_eq!(
        received[0].body,
        json!({
            "model": "claude-opus-5-5",
            "max_tokens": 1000,
            "system": "You count birds.",
            "tools": [{
                "name": "count",
                "description": "Writes down.",
                "input_schema": {
                    "type": "object",
                    "properties": {"number": {"type": "integer", "description": "How many."}},
                    "required": ["number"],
                },
            }],
            "tool_choice": {"type": "auto"},
            "messages": [asked],
            "output_config": {"effort": "medium"},
            "cache_control": {"type": "ephemeral"},
            "inference_geo": "global",
            "stream": true,
        })
    );
    // The two sides take turns, with the results first.
    let done = |id: &str, text: &str, failed: bool| json!({"type": "tool_result", "tool_use_id": id, "content": text, "is_error": failed});
    assert_eq!(
        received[1].body["messages"],
        json!([
            asked,
            {"role": "assistant", "content": [
                {"type": "thinking", "thinking": "", "signature": "c2lnbmVk+/="},
                {"type": "tool_use", "id": "id-1", "name": "count", "input": input},
                {"type": "tool_use", "id": "id-2", "name": "count", "input": {}},
            ]},
            {"role": "user", "content": [
                done("id-1", "no room", true),
                done("id-2", "fine", false),
                text("Go on."),
                text("Please."),
            ]},
        ])
    );
}

#[test]
fn an_empty_answer_is_not_sent_back() {
    let mut events = events("end_turn", &[]);
    events.drain(2..5);
    let server = StandIn::start(Answer::Reply(200, streamed(&events)));
    let thinker = thinker(server.url());
    let mut request = question();
    let turn = thinker.think(&request).unwrap().turn;
    request.turns.push(Turn::Model(turn));
    request.turns.push(Turn::Person("Well?".into()));
    thinker.think(&request).unwrap();
    let messages = &server.received()[1].body["messages"];
    assert_eq!(messages.as_array().unwrap().len(), 1, "{messages}");
}

fn micros(thinker: &ClaudeThinker, request: &ThinkRequest) -> u64 {
    match thinker.most(request) {
        Charge::Money(cost) => cost.as_micros(),
        Charge::Plan => panic!("a key is paid by the token"),
    }
}

#[test]
fn the_most_counts_everything_at_its_dearest() {
    let thinker = thinker(&nobody());
    let small = question();
    let most = micros(&thinker, &small);
    let bytes = super::body(&small).to_string().len() as u64;
    // Every byte and Anthropic's own words as kept tokens, and all of the room.
    assert_eq!(most, (bytes + 286) * 5 + 20_000);

    let with = |original: Json| {
        let mut request = small.clone();
        request.turns.push(Turn::Model(ModelTurn {
            text: String::new(),
            calls: Vec::new(),
            original: original.to_string(),
        }));
        micros(&thinker, &request)
    };
    let block = json!({"type": "thinking", "thinking": "", "signature": "x".repeat(100_000)});
    assert!(with(json!({"content": [block]})) >= most + 500_000);
    // Hidden thinking that goes back in a short form still counts.
    let block = json!({"type": "thinking", "thinking": "", "signature": "x"});
    let long = with(json!({"content": [block], "output_tokens": 30_000}));
    assert!(long >= most + 150_000, "{long}");
}

#[test]
fn the_thinking_of_an_answer_is_remembered() {
    let server = answering(Reply::Says("Two.".into()));
    let thought = thinker(server.url()).think(&question()).unwrap();
    assert_eq!(super::original(&thought.turn.original).1, 1_000);
}

#[test]
fn the_cost_never_comes_out_too_low() {
    let costs = |start: Json, end: Json| {
        let mut events = events("end_turn", &[]);
        let last = events.len() - 2;
        events[0]["message"]["usage"] = start;
        events[last]["usage"] = end;
        let server = StandIn::start(Answer::Reply(200, streamed(&events)));
        let thinker = thinker(server.url());
        let cost = thinker.think(&question()).unwrap().charge;
        (cost, thinker.most(&question()))
    };
    let start = json!({"input_tokens": 10, "cache_creation_input_tokens": 20,
        "cache_read_input_tokens": 1000, "output_tokens": 1});
    let (cost, _) = costs(start, json!({"output_tokens": 50}));
    assert_eq!(cost, Charge::Money(Cost::micros(40 + 100 + 200 + 1_000)));
    // The last count of each kind is the right one.
    let start = json!({"input_tokens": 10, "output_tokens": 1});
    let end = json!({"input_tokens": 100, "cache_read_input_tokens": null, "output_tokens": 50});
    assert_eq!(
        costs(start, end).0,
        Charge::Money(Cost::micros(400 + 1_000))
    );
    for (start, end) in [
        (json!(null), json!(null)),
        (json!({}), json!({"output_tokens": 50})),
        (json!({"input_tokens": 0}), json!({"output_tokens": 50})),
    ] {
        let (cost, most) = costs(start, end);
        assert_eq!(cost, most);
    }
}

#[test]
fn a_refusal_says_why_and_counts_what_it_used() {
    let server = answering(Reply::Refuses);
    let thought = thinker(server.url()).think(&question()).unwrap();
    let Stop::Refused(why) = thought.stop else {
        panic!("{:?}", thought.stop)
    };
    assert!(why.ends_with("refused this text: bio: Too wild"), "{why}");
    let cost = Cost::micros(400 + 2_000 + 20_000);
    assert_eq!(thought.charge, Charge::Money(cost));
}

/// After checking what must hold for every failure.
fn failure(answer: Answer) -> ThinkError {
    let server = StandIn::start(answer);
    let thinker = thinker(server.url()).waiting(Duration::from_millis(500));
    let error = thinker.think(&question()).unwrap_err();
    assert_eq!(server.received().len(), 1, "tried again: {error}");
    let said = error.to_string();
    assert!(!said.contains(KEY) && !said.contains('\n'), "{said}");
    error
}

#[test]
fn each_refused_request_has_its_own_message() {
    for (status, kind, expected) in [
        (400, "invalid_request_error", "did not accept"),
        (401, "authentication_error", "rejected the API key"),
        (402, "billing_error", "payment"),
        (403, "permission_error", "does not let this API key"),
        (413, "request_too_large", "too much for one request"),
        (429, "rate_limit_error", "too many requests"),
    ] {
        let error = json!({"type": kind, "message": format!("Some\nkey {KEY}.")});
        let body = json!({"type": "error", "error": error, "request_id": "req"});
        let error = failure(Answer::Reply(status, body.to_string()));
        assert!(matches!(error, ThinkError::Free(_)), "{error}");
        let said = error.to_string();
        assert!(said.contains(expected), "{said}");
        let end = format!("[{kind}]: Some key [key]. Nothing was charged");
        assert!(said.ends_with(&end), "{said}");
    }
    let error = failure(Answer::Reply(307, String::new()));
    assert!(error.to_string().contains("[HTTP 307]"), "{error}");
}

#[test]
fn an_answer_that_may_have_been_charged_says_so() {
    let whole = says("Two.");
    let error = json!({"type": "error", "error": {"type": "overloaded_error", "message": KEY}});
    let mut broken = events("end_turn", &[]);
    broken.truncate(4);
    let cut = streamed(&broken);
    broken.push(error.clone());
    for (answer, expected) in [
        (Answer::HangUp, "connection to Anthropic broke"),
        (Answer::Half(whole.clone()), "connection to Anthropic broke"),
        (Answer::Silence, "took too long"),
        (Answer::Reply(200, "data: {".into()), "could not be read"),
        (Answer::Reply(200, String::new()), "broke off"),
        (Answer::Reply(200, cut), "broke off"),
        (Answer::Reply(200, streamed(&broken)), "too busy"),
        (
            Answer::Reply(200, reply("pause_turn", &[])),
            "did not finish its answer: pause_turn",
        ),
        (Answer::Reply(529, error.to_string()), "too busy"),
        (Answer::Reply(502, "<html>".into()), "too busy"),
    ] {
        let error = failure(answer);
        assert!(matches!(error, ThinkError::MaybeCharged(_)), "{error}");
        let said = error.to_string();
        assert!(said.contains(expected), "{said}");
        assert!(said.contains("may have been charged"), "{said}");
    }
}

#[test]
fn nothing_is_charged_when_nothing_is_sent() {
    let error = thinker(&nobody()).think(&question()).unwrap_err();
    assert!(matches!(error, ThinkError::Free(_)), "{error}");
    assert!(error.to_string().contains("cannot reach Anthropic"));

    let server = answering(Reply::Says("Two.".into()));
    let thinker = ClaudeThinker::new(Arc::new(MemoryKeys::default())).at(server.url());
    let error = thinker.ready().unwrap_err().to_string();
    assert!(error.contains("story key set anthropic"), "{error}");
    let error = thinker.think(&question()).unwrap_err();
    assert!(matches!(error, ThinkError::Free(_)), "{error}");
    assert!(server.received().is_empty());
}

#[test]
fn a_call_without_a_name_is_a_bad_call() {
    let mut nameless = call("x", "count", "{}");
    nameless.0["name"] = json!(null);
    let server = StandIn::start(Answer::Reply(200, reply("tool_use", &[nameless])));
    let thought = thinker(server.url()).think(&question()).unwrap();
    assert!(matches!(thought.stop, Stop::BadCall(_)));
}
