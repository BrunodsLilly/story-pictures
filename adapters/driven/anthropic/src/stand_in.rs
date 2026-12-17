//! Anthropic's replies, and a local server that gives them in tests.

use https::stand_in::streamed;
pub use https::stand_in::{Answer, Received, StandIn};
use serde_json::{Value, json};

/// What Claude replies when it only says something.
pub fn says(text: &str) -> String {
    let (one, two) = text.split_at(text.len() / 2);
    let deltas = [one, two].map(|text| json!({"type": "text_delta", "text": text}));
    reply(
        "end_turn",
        &[(json!({"type": "text", "text": ""}), deltas.to_vec())],
    )
}

/// What it replies when it uses tools: each with its id, name and input.
pub fn calls(calls: &[(&str, &str, Value)]) -> String {
    let blocks: Vec<_> = calls
        .iter()
        .map(|(id, name, input)| call(id, name, &input.to_string()))
        .collect();
    reply("tool_use", &blocks)
}

/// A call with its input as written, in two parts.
pub fn call(id: &str, name: &str, input: &str) -> (Value, Vec<Value>) {
    let middle = (input.len() / 2..).find(|i| input.is_char_boundary(*i));
    let (one, two) = input.split_at(middle.unwrap_or_default());
    let delta = |text| json!({"type": "input_json_delta", "partial_json": text});
    let block = json!({"type": "tool_use", "id": id, "name": name, "input": {}});
    (block, vec![delta(""), delta(one), delta(two)])
}

/// A streamed reply in the documented shape: 100 tokens in, 400 that it keeps,
/// 1,000 out. Each block comes with its parts.
pub fn reply(stop: &str, blocks: &[(Value, Vec<Value>)]) -> String {
    streamed(&events(stop, blocks))
}

pub fn events(stop: &str, blocks: &[(Value, Vec<Value>)]) -> Vec<Value> {
    let thought = (
        json!({"type": "thinking", "thinking": "", "signature": ""}),
        vec![json!({"type": "signature_delta", "signature": "c2lnbmVk+/="})],
    );
    let usage = json!({
        "input_tokens": 100,
        "cache_creation_input_tokens": 400,
        "cache_read_input_tokens": 0,
        "output_tokens": 3,
    });
    let mut events = vec![
        json!({"type": "message_start", "message": {
            "id": "msg_test",
            "type": "message",
            "role": "assistant",
            "model": "claude-opus-5-5",
            "content": [],
            "stop_reason": null,
            "usage": usage,
        }}),
        json!({"type": "ping"}),
    ];
    for (index, (block, deltas)) in std::iter::once(&thought).chain(blocks).enumerate() {
        events.push(json!({
            "type": "content_block_start", "index": index, "content_block": block,
        }));
        for delta in deltas {
            events.push(json!({"type": "content_block_delta", "index": index, "delta": delta}));
        }
        events.push(json!({"type": "content_block_stop", "index": index}));
    }
    events.push(json!({
        "type": "message_delta",
        "delta": {"stop_reason": stop, "stop_sequence": null},
        "usage": {"output_tokens": 1000},
    }));
    events.push(json!({"type": "message_stop"}));
    events
}
