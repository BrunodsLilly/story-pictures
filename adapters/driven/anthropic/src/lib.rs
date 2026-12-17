//! Thinks with Claude Opus 5.5, through Anthropic's Messages API:
//! <https://platform.claude.com/docs/en/api/messages/create>, checked 2026-12-16.
//! Anthropic has no model that makes pictures, so there is no painter here.

mod reply;
#[cfg(any(test, feature = "testing"))]
pub mod stand_in;
#[cfg(test)]
mod tests;

use std::{sync::Arc, time::Duration};

use domain::Cost;
use https::{
    Service, Wire,
    json::{items, object},
};
use ports::{
    driven::{KeyStore, PortError, PortResult, ThinkError, Thinker},
    thinking::{Charge, ThinkRequest, Thought, Turn},
};
use serde_json::{Value as Json, json};

pub static ANTHROPIC: Service = Service {
    id: "anthropic",
    product: "Claude",
    company: "Anthropic",
    usage: "the Claude Console",
    base_url: "https://api.anthropic.com",
    key_header: ("x-api-key", ""),
    headers: &[("anthropic-version", "2026-10-21")],
    // The answer is streamed, so it cannot be lost to a silent line. This is
    // enough for all of it at 20 tokens a second.
    timeout: Duration::from_secs(30 * 60),
};

const THINKING: &str = "thinking with Claude";
const MODEL: &str = "claude-opus-5-5";
/// How hard it thinks, which cannot be turned off. The default, but said, so that
/// a change of the default changes nothing here:
/// <https://platform.claude.com/docs/en/build-with-claude/effort>
const EFFORT: &str = "medium";

/// Millionths of a dollar for a million tokens, however long the conversation:
/// <https://platform.claude.com/docs/en/about-claude/pricing>, checked 2026-12-16.
const INPUT: u64 = 4_000_000;
/// Tokens that it also keeps for the next request, for 5 minutes.
const KEPT: u64 = 5_000_000;
/// Tokens that it had kept.
const CACHED: u64 = 200_000;
/// What it writes, and its hidden thinking.
const OUTPUT: u64 = 20_000_000;
/// What Anthropic adds to a request that has tools, on the same page.
const TOOL_PROMPT: u64 = 286;

pub struct ClaudeThinker(Wire);

impl ClaudeThinker {
    pub fn new(keys: Arc<dyn KeyStore>) -> Self {
        Self(Wire::new(&ANTHROPIC, keys))
    }

    /// Sends requests, and the key with them, somewhere other than Anthropic.
    pub fn at(self, base_url: &str) -> Self {
        Self(self.0.at(base_url))
    }

    pub fn waiting(self, timeout: Duration) -> Self {
        Self(self.0.waiting(timeout))
    }
}

impl Thinker for ClaudeThinker {
    fn model(&self) -> &str {
        MODEL
    }

    fn ready(&self) -> PortResult<()> {
        self.0.key(THINKING).map(|_| ())
    }

    /// Counts every byte sent as a token, at the dearest price for input. A token
    /// is never less than one byte. Only Claude's earlier thinking goes back in a
    /// form that could be shorter than it counts for, so that is added as it was
    /// counted then. `max_tokens` is a hard stop that covers the thinking:
    /// <https://platform.claude.com/docs/en/build-with-claude/adaptive-thinking>
    fn most(&self, request: &ThinkRequest) -> Charge {
        Charge::Money(most(request))
    }

    fn think(&self, request: &ThinkRequest) -> Result<Thought, ThinkError> {
        let key = self.0.key(THINKING).map_err(ThinkError::Free)?;
        let sent = body(request).to_string();
        let reply = self.0.post("/v1/messages", key, sent, "The answer");
        let reply = reply.map_err(|none| none.while_thinking(THINKING))?;
        if reply.status == 200 {
            reply::read(&reply.text, most(request), key)
        } else {
            Err(reply::refusal(reply.status, &reply.text, key))
        }
    }
}

fn most(request: &ThinkRequest) -> Cost {
    let sent = body(request).to_string().len() as u64;
    let thought = request.turns.iter().map(|turn| match turn {
        Turn::Model(turn) => original(&turn.original).1,
        Turn::Person(_) | Turn::Results(_) => 0,
    });
    let input = sent + TOOL_PROMPT + thought.sum::<u64>();
    price(0, input, 0, u64::from(request.most_output))
}

fn price(input: u64, kept: u64, cached: u64, output: u64) -> Cost {
    let total = input * INPUT + kept * KEPT + cached * CACHED + output * OUTPUT;
    Cost::micros(total.div_ceil(1_000_000))
}

fn body(request: &ThinkRequest) -> Json {
    let tools = request.tools.iter().map(|tool| {
        json!({
            "name": tool.name,
            "description": tool.about,
            "input_schema": object(&tool.input),
        })
    });
    json!({
        "model": MODEL,
        "max_tokens": request.most_output,
        "system": request.instructions,
        "tools": tools.collect::<Vec<_>>(),
        // Anything that forces a tool is refused, because it always thinks.
        "tool_choice": {"type": "auto"},
        "messages": messages(&request.turns),
        "output_config": {"effort": EFFORT},
        // Keeps the conversation so far for 5 minutes. Each turn sends all of it
        // again, which then costs a twentieth.
        "cache_control": {"type": "ephemeral"},
        // A workspace may have the United States as its default, which costs a
        // tenth more than these prices:
        // <https://platform.claude.com/docs/en/manage-claude/data-residency>
        "inference_geo": "global",
        "stream": true,
    })
}

/// The two sides must take turns, so what one says in a row is joined. Results of
/// tools come before any words, as Anthropic asks:
/// <https://platform.claude.com/docs/en/agents-and-tools/tool-use/handle-tool-calls>
fn messages(turns: &[Turn]) -> Vec<Json> {
    let mut messages: Vec<(&str, Vec<Json>)> = Vec::new();
    for turn in turns {
        let (role, blocks) = match turn {
            Turn::Person(said) => ("user", vec![json!({"type": "text", "text": said})]),
            Turn::Model(turn) => ("assistant", original(&turn.original).0),
            Turn::Results(results) => {
                let results = results.iter().map(|result| {
                    json!({
                        "type": "tool_result",
                        "tool_use_id": result.call,
                        "content": result.text,
                        "is_error": result.failed,
                    })
                });
                ("user", results.collect())
            }
        };
        match messages.last_mut() {
            // An answer of nothing may not be sent back.
            _ if blocks.is_empty() => {}
            Some((last, so_far)) if *last == role => so_far.extend(blocks),
            _ => messages.push((role, blocks)),
        }
    }
    let messages = messages.into_iter();
    messages
        .map(|(role, content)| json!({"role": role, "content": content}))
        .collect()
}

/// What `reply::read` kept of an answer: its blocks, which must go back whole
/// because Anthropic checks the signatures of its thoughts, and how many tokens
/// it was.
fn original(kept: &str) -> (Vec<Json>, u64) {
    let kept: Json = serde_json::from_str(kept).unwrap_or_default();
    let blocks = items(&kept["content"]).cloned().collect();
    (blocks, kept["output_tokens"].as_u64().unwrap_or_default())
}

fn failed(why: &str) -> PortError {
    PortError::new(THINKING, why)
}
