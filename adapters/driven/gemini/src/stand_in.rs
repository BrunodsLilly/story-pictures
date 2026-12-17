//! Google's replies, and a local server that gives them in tests.

use base64::{Engine, engine::general_purpose::STANDARD};
pub use https::stand_in::{Answer, Received, StandIn};
use serde_json::{Value, json};

/// Draws this picture for every request.
pub fn drawing(picture: &[u8]) -> StandIn {
    StandIn::start(Answer::Reply(200, picture_reply(picture)))
}

/// A reply in the documented shape: thinking first, then the picture.
pub fn picture_reply(picture: &[u8]) -> String {
    let image = |bytes: &[u8]| json!({"type": "image", "mime_type": "image/jpeg", "data": STANDARD.encode(bytes)});
    json!({
        "id": "v1_test",
        "model": "gemini-nano-banana-3",
        "object": "interaction",
        "status": "completed",
        "steps": [
            {"type": "thought", "signature": "x", "summary": [image(b"a draft")]},
            {"type": "model_output", "content": [
                {"type": "text", "text": "Here it is."},
                image(picture),
            ]},
        ],
        "usage": {
            "total_input_tokens": 1400,
            "total_output_tokens": 1690,
            "output_tokens_by_modality": [
                {"modality": "text", "tokens": 10},
                {"modality": "image", "tokens": 1680},
            ],
            "total_thought_tokens": 200,
            "total_tokens": 3290,
        },
    })
    .to_string()
}

/// What the thinking model replies when it only says something.
pub fn says(text: &str) -> String {
    let content = json!([{"type": "text", "text": text}]);
    thinking_reply(
        "completed",
        vec![json!({"type": "model_output", "content": content})],
    )
}

/// What it replies when it uses tools: each with its id, name and arguments.
pub fn calls(calls: &[(&str, &str, Value)]) -> String {
    let steps = calls.iter().map(|(id, name, arguments)| {
        json!({"type": "function_call", "id": id, "name": name, "arguments": arguments})
    });
    thinking_reply("requires_action", steps.collect())
}

/// A reply in the documented shape: 500 tokens in, 300 out, 700 of thinking.
pub fn thinking_reply(status: &str, mut steps: Vec<Value>) -> String {
    steps.insert(0, json!({"type": "thought", "signature": "c2lnbmVk+/="}));
    json!({
        "id": "v1_test",
        "model": "gemini-4-hydrogen",
        "object": "interaction",
        "status": status,
        "steps": steps,
        "usage": {
            "total_input_tokens": 500,
            "total_output_tokens": 300,
            "total_thought_tokens": 700,
            "total_cached_tokens": 0,
            "total_tool_use_tokens": 0,
            "total_tokens": 1500,
        },
    })
    .to_string()
}
