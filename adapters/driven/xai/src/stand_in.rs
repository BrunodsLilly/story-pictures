//! xAI's replies, and a local server that gives them in tests.

use base64::{Engine, engine::general_purpose::STANDARD};
use https::stand_in::streamed;
pub use https::stand_in::{Answer, Received, StandIn};
use serde_json::{Value, json};

/// A picture in the documented shape, for 10 cents.
pub fn picture_reply(picture: &[u8]) -> String {
    let data = json!({"b64_json": STANDARD.encode(picture), "mime_type": "image/jpeg"});
    json!({"data": [data], "usage": {"cost_in_usd_ticks": 1_000_000_000_u64}}).to_string()
}

/// What Grok replies when it only says something.
pub fn says(text: &str) -> String {
    let content = json!([{"type": "output_text", "text": text, "annotations": []}]);
    reply(vec![json!({
        "type": "message",
        "role": "assistant",
        "id": "msg_test",
        "content": content,
        "status": "completed",
    })])
}

/// What it replies when it uses tools: each with its id, name and input.
pub fn calls(calls: &[(&str, &str, Value)]) -> String {
    let calls = calls.iter();
    reply(
        calls
            .map(|(id, name, input)| call(id, name, &input.to_string()))
            .collect(),
    )
}

/// A call with its input as written.
pub fn call(id: &str, name: &str, input: &str) -> Value {
    json!({
        "type": "function_call",
        "id": format!("fc_{id}"),
        "call_id": id,
        "name": name,
        "arguments": input,
        "status": "completed",
    })
}

pub fn reply(output: Vec<Value>) -> String {
    ended("completed", output, json!({}))
}

/// A streamed reply in the documented shape, for 2 cents: 2,000 tokens in, 1,500
/// out. `more` is added to the response.
pub fn ended(status: &str, mut output: Vec<Value>, more: Value) -> String {
    output.insert(
        0,
        json!({"type": "reasoning", "id": "rs_test", "summary": [], "encrypted_content": "bG9ja2Vk"}),
    );
    let mut response = json!({
        "id": "test",
        "model": "grok-4.7",
        "object": "response",
        "status": status,
        "output": output,
        "usage": {
            "input_tokens": 2000,
            "input_tokens_details": {"cached_tokens": 0},
            "output_tokens": 1500,
            "output_tokens_details": {"reasoning_tokens": 1200},
            "total_tokens": 3500,
            "cost_in_usd_ticks": 200_000_000,
        },
    });
    for (name, value) in more.as_object().into_iter().flatten() {
        response[name] = value.clone();
    }
    let started = json!({"status": "in_progress", "output": [], "usage": null});
    streamed(&[
        json!({"type": "response.created", "sequence_number": 0, "response": started}),
        json!({"type": "response.output_text.delta", "sequence_number": 1, "delta": "Hm"}),
        json!({"type": format!("response.{status}"), "sequence_number": 2, "response": response}),
    ])
}
