use std::{sync::Arc, time::Duration};

use domain::Cost;
use fakes::MemoryKeys;
use https::stand_in::{nobody, streamed, written};
use ports::{
    contract::Reply,
    driven::{ThinkError, Thinker},
    thinking::{Charge, Field, ModelTurn, Shape, Stop, ThinkRequest, Tool, ToolResult, Turn},
};
use serde_json::{Value as Json, json};

use super::{KEY, keys};
use crate::{
    GrokThinker,
    stand_in::{Answer, StandIn, call, calls, ended, reply, says},
};

fn thinker(url: &str) -> GrokThinker {
    GrokThinker::new(keys()).at(url)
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

/// In the shapes that xAI documents.
fn answer(wanted: Reply) -> Answer {
    let half = || vec![call("x", "count", r#"{"number": 1, "no"#)];
    let stream = match wanted {
        Reply::Says(text) => says(&text),
        Reply::Calls(wanted) => {
            let wanted: Vec<_> = wanted
                .iter()
                .map(|c| (c.id.as_str(), c.name.as_str(), written(&c.input)))
                .collect();
            calls(&wanted)
        }
        Reply::CutOff => incomplete("max_output_tokens", half()),
        Reply::Refuses => incomplete("content_filter", Vec::new()),
        Reply::BadCall => reply(half()),
        Reply::Lost => return Answer::HangUp,
    };
    Answer::Reply(200, stream)
}

fn incomplete(reason: &str, output: Vec<Json>) -> String {
    let more = json!({"incomplete_details": {"reason": reason}});
    ended("incomplete", output, more)
}

#[test]
fn the_grok_thinker_meets_the_contract() {
    ports::contract::thinker(&|replies| {
        let mut replies = replies.into_iter();
        let server = StandIn::answering(move |_| answer(replies.next().expect("no more")));
        Box::new(thinker(server.url()))
    });
}

#[test]
fn sends_the_documented_shape_and_returns_each_turn_whole() {
    let server = StandIn::start(Answer::Reply(
        200,
        calls(&[
            ("id-1", "count", json!({"number": 2})),
            ("id-2", "count", json!({})),
        ]),
    ));
    let thinker = thinker(server.url());
    let mut request = question();
    let thought = thinker.think(&request).unwrap();
    assert_eq!(thought.charge, Charge::Money(Cost::micros(20_000)));
    request.turns.push(Turn::Model(thought.turn));
    let result = |call: &str, text: &str, failed| ToolResult {
        call: call.into(),
        name: "count".into(),
        text: text.into(),
        failed,
    };
    request.turns.push(Turn::Results(vec![
        result("id-1", "no room", true),
        result("id-2", "fine", false),
    ]));
    thinker.think(&request).unwrap();

    let received = server.received();
    let head = received[0].head.to_lowercase();
    assert!(head.starts_with("post /v1/responses http/1.1\r\n"));
    assert!(head.contains(&format!("authorization: bearer {KEY}\r\n")));
    let mut body = received[0].body.clone();
    let conversation = body["prompt_cache_key"].take();
    assert_eq!(conversation.as_str().unwrap().len(), 16);
    let asked = json!({"role": "user", "content": "How many?"});
    assert_eq!(
        body,
        json!({
            "model": "grok-4.7",
            "instructions": "You count birds.",
            "input": [asked],
            "tools": [{
                "type": "function",
                "name": "count",
                "description": "Writes down.",
                "parameters": {
                    "type": "object",
                    "properties": {"number": {"type": "integer", "description": "How many."}},
                    "required": ["number"],
                },
            }],
            "tool_choice": "auto",
            "reasoning": {"effort": "medium"},
            "max_output_tokens": 1000,
            "store": false,
            "include": ["reasoning.encrypted_content"],
            "prompt_cache_key": null,
            "service_tier": "default",
            "stream": true,
        })
    );
    // The locked thinking goes back in its place, and the conversation is the same.
    let done = |id: &str, text: &str| json!({"type": "function_call_output", "call_id": id, "output": text});
    assert_eq!(
        received[1].body["input"],
        json!([
            asked,
            {"type": "reasoning", "id": "rs_test", "summary": [], "encrypted_content": "bG9ja2Vk"},
            call("id-1", "count", r#"{"number":2}"#),
            call("id-2", "count", "{}"),
            done("id-1", "Failed: no room"),
            done("id-2", "fine"),
        ])
    );
    assert_eq!(received[1].body["prompt_cache_key"], conversation);
}

/// xAI has no hard stop for hidden thinking but the window itself.
#[test]
fn the_most_is_a_whole_window_at_the_price_that_may_hold() {
    let thinker = thinker(&nobody());
    let with = |signature: usize, output_tokens: u64| {
        let mut request = question();
        let output = json!([{"type": "reasoning", "encrypted_content": "x".repeat(signature)}]);
        request.turns.push(Turn::Model(ModelTurn {
            text: String::new(),
            calls: Vec::new(),
            original: json!({"output": output, "output_tokens": output_tokens}).to_string(),
        }));
        thinker.most(&request)
    };
    let (short, long) = (Cost::micros(3_000_000), Cost::micros(6_000_000));
    assert_eq!(thinker.most(&question()), Charge::Money(short));
    assert_eq!(with(150_000, 0), Charge::Money(short));
    assert_eq!(with(190_000, 0), Charge::Money(long));
    // Hidden thinking that goes back in a short form still counts.
    assert_eq!(with(1, 190_000), Charge::Money(long));
}

#[test]
fn the_thinking_of_an_answer_is_remembered() {
    let server = StandIn::start(answer(Reply::Says("Two.".into())));
    let turn = thinker(server.url()).think(&question()).unwrap().turn;
    let original: Json = serde_json::from_str(&turn.original).unwrap();
    assert_eq!(original["output_tokens"], 1_500);
}

#[test]
fn the_cost_never_comes_out_too_low() {
    let cost = |usage: Json| {
        let more = json!({ "usage": usage });
        let server = StandIn::start(Answer::Reply(200, ended("completed", vec![], more)));
        match thinker(server.url()).think(&question()).unwrap().charge {
            Charge::Money(cost) => cost.as_micros(),
            Charge::Plan => panic!("a key is paid by the token"),
        }
    };
    // What xAI says it charged, rounded up.
    assert_eq!(
        cost(json!({"input_tokens": 1, "cost_in_usd_ticks": 10_001})),
        2
    );
    // Without that, the tokens count. Its examples count the hidden thinking in
    // the output, or only in the total.
    let details = json!({"cached_tokens": 800});
    let usage = json!({"input_tokens": 1000, "input_tokens_details": details,
        "output_tokens": 500, "total_tokens": 1500});
    assert_eq!(cost(usage), 400 + 400 + 3_000);
    let usage = json!({"input_tokens": 1000, "output_tokens": 100, "total_tokens": 1500});
    assert_eq!(cost(usage), 2_000 + 3_000);
    // A long conversation costs twice as much for all of it.
    let usage = json!({"input_tokens": 200_000, "output_tokens": 1000});
    assert_eq!(cost(usage), 800_000 + 12_000);
    for unknown in [json!(null), json!({}), json!({"output_tokens": 5})] {
        assert_eq!(cost(unknown), 3_000_000);
    }
}

#[test]
fn a_refusal_in_words_is_a_refusal() {
    let message =
        json!({"type": "message", "content": [{"type": "refusal", "refusal": "Too wild."}]});
    let server = StandIn::start(Answer::Reply(200, reply(vec![message])));
    let stop = thinker(server.url()).think(&question()).unwrap().stop;
    assert_eq!(
        stop,
        Stop::Refused("Grok refused this text: Too wild".into())
    );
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
fn failures_say_whether_they_may_have_been_charged() {
    let error = |message: &str| json!({"code": "x", "error": message}).to_string();
    for (status, message) in [(401, KEY), (400, "Incorrect API key"), (429, "slow")] {
        let error = failure(Answer::Reply(status, error(message)));
        assert!(matches!(error, ThinkError::Free(_)), "{error}");
        assert!(error.to_string().ends_with("Nothing was charged"));
    }
    let failed = ended("failed", vec![], json!({"error": {"message": KEY}}));
    let started = says("Two.").split_once("\n\n").unwrap().0.to_owned();
    let event = streamed(&[json!({"type": "error", "message": "Lost it"})]);
    for (answer, expected) in [
        // Breaking the usage rules costs money before anything is written.
        (Answer::Reply(400, error("No")), "breaks its usage rules"),
        (Answer::Reply(403, error("No")), "breaks its usage rules"),
        (Answer::Reply(503, error("No")), "too busy"),
        (Answer::HangUp, "connection to xAI broke"),
        (Answer::Half(says("Two.")), "connection to xAI broke"),
        (Answer::Silence, "took too long"),
        (Answer::Reply(200, "data: {".into()), "could not be read"),
        (Answer::Reply(200, String::new()), "broke off"),
        (Answer::Reply(200, started), "broke off"),
        (
            Answer::Reply(200, failed),
            "did not finish its answer: [key]",
        ),
        (
            Answer::Reply(200, event),
            "did not finish its answer: Lost it",
        ),
    ] {
        let error = failure(answer);
        assert!(matches!(error, ThinkError::MaybeCharged(_)), "{error}");
        let said = error.to_string();
        assert!(said.contains(expected), "{said}");
        assert!(said.contains("may have been charged"), "{said}");
    }
    let error = thinker(&nobody()).think(&question()).unwrap_err();
    assert!(matches!(error, ThinkError::Free(_)), "{error}");
}

#[test]
fn without_a_key_nothing_is_sent() {
    let server = StandIn::start(Answer::HangUp);
    let thinker = GrokThinker::new(Arc::new(MemoryKeys::default())).at(server.url());
    let error = thinker.ready().unwrap_err().to_string();
    assert!(error.contains("story key set xai"), "{error}");
    let error = thinker.think(&question()).unwrap_err();
    assert!(matches!(error, ThinkError::Free(_)), "{error}");
    assert!(server.received().is_empty());
}

#[test]
fn a_call_without_a_name_is_a_bad_call() {
    let mut nameless = call("x", "count", "{}");
    nameless["name"] = json!(null);
    let server = StandIn::start(Answer::Reply(200, reply(vec![nameless])));
    let thought = thinker(server.url()).think(&question()).unwrap();
    assert!(matches!(thought.stop, Stop::BadCall(_)));
}
