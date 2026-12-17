//! Thinks with Gemini 4 Hydrogen, which Google recommends for everyday agents:
//! <https://ai.google.dev/gemini-api/docs/whats-new-gemini-4-hydrogen>
//! The shape of requests and replies, for tools without storing anything at
//! Google: <https://ai.google.dev/gemini-api/docs/function-calling#stateless-function-calling>
//! and <https://aistudio.google.com/api-reference/interactions-api>. All checked 2026-12-16.

use std::{sync::Arc, time::Duration};

use domain::{ApiKey, Cost};
use https::{
    Wire, detail,
    json::{items, object, value},
};
use ports::{
    driven::{KeyStore, PortError, PortResult, ThinkError, Thinker},
    thinking::{Charge, ModelTurn, Stop, ThinkRequest, Thought, ToolCall, Turn},
};
use serde::Deserialize;
use serde_json::{Value as Json, json};

use crate::{
    GOOGLE, PATH,
    reply::{Fault, explain},
};

const THINKING: &str = "thinking with Gemini";
const MODEL: &str = "gemini-4-hydrogen";
/// Below Google's default of `high`, which costs more. The app checks what the
/// model writes, so a slip costs one more turn.
const THINKING_LEVEL: &str = "medium";

/// Millionths of a dollar for a million tokens, standard tier:
/// <https://ai.google.dev/gemini-api/docs/pricing#gemini-4-hydrogen>
/// $1.50, and a quarter more from 2027-01-12 for tokens that Google also keeps
/// in its cache. Replies do not say which ones it kept, so all count as kept:
/// <https://ai.google.dev/gemini-api/docs/caching#gemini-4-caching-pricing-changes>
const INPUT: u64 = 1_875_000;
/// $0.075, for tokens read back from the cache.
const CACHED: u64 = 75_000;
/// $7.50, for what it writes and for its hidden thinking.
const OUTPUT: u64 = 7_500_000;

/// Google's codes for a call that cannot be read:
/// <https://ai.google.dev/gemini-api/docs/api-errors#generation-error-codes>
const BAD_CALLS: &[&str] = &[
    "malformed_function_call",
    "malformed_tool_call",
    "unexpected_tool_call",
    "too_many_tool_calls",
];

const REFUSED: &str = "Gemini's safety or content filters refused this text";

pub struct GeminiThinker(Wire);

impl GeminiThinker {
    pub fn new(keys: Arc<dyn KeyStore>) -> Self {
        Self(Wire::new(&GOOGLE, keys))
    }

    /// Sends requests, and the key with them, somewhere other than Google.
    pub fn at(self, base_url: &str) -> Self {
        Self(self.0.at(base_url))
    }

    pub fn waiting(self, timeout: Duration) -> Self {
        Self(self.0.waiting(timeout))
    }
}

impl Thinker for GeminiThinker {
    fn model(&self) -> &str {
        MODEL
    }

    fn ready(&self) -> PortResult<()> {
        self.0.key(THINKING).map(|_| ())
    }

    /// Counts every byte sent as a token. A token is about 4 letters and never
    /// less than one byte, so this is several times too high for the input,
    /// which is the cheap part. `max_output_tokens` is a hard stop that covers
    /// the thinking: <https://ai.google.dev/gemini-api/docs/thinking#token-limits>
    fn most(&self, request: &ThinkRequest) -> Charge {
        Charge::Money(most(request))
    }

    fn think(&self, request: &ThinkRequest) -> Result<Thought, ThinkError> {
        let key = self.0.key(THINKING).map_err(ThinkError::Free)?;
        let sent = body(request).to_string();
        let reply = self.0.post(PATH, key, sent, "The answer");
        let reply = reply.map_err(|none| none.while_thinking(THINKING))?;
        if reply.status == 200 {
            read(&reply.text, most(request), key)
        } else {
            refusal(reply.status, &reply.text, key)
        }
    }
}

fn most(request: &ThinkRequest) -> Cost {
    let sent = body(request).to_string().len() as u64;
    price(sent, 0, u64::from(request.most_output))
}

fn body(request: &ThinkRequest) -> Json {
    let tools = request.tools.iter().map(|tool| {
        json!({
            "type": "function",
            "name": tool.name,
            "description": tool.about,
            "parameters": object(&tool.input),
        })
    });
    json!({
        "model": MODEL,
        "system_instruction": request.instructions,
        "input": request.turns.iter().flat_map(steps).collect::<Vec<_>>(),
        "tools": tools.collect::<Vec<_>>(),
        "generation_config": {
            "thinking_level": THINKING_LEVEL,
            "max_output_tokens": request.most_output,
        },
        // Otherwise Google keeps the conversation for 55 days.
        "store": false,
    })
}

fn steps(turn: &Turn) -> Vec<Json> {
    let text = |text: &str| json!([{"type": "text", "text": text}]);
    match turn {
        Turn::Person(said) => vec![json!({"type": "user_input", "content": text(said)})],
        // Written by `read`, below. It must go back whole: Google checks the
        // signatures of its thoughts.
        Turn::Model(turn) => serde_json::from_str(&turn.original).unwrap_or_default(),
        Turn::Results(results) => {
            let results = results.iter().map(|result| {
                json!({
                    "type": "function_result",
                    "call_id": result.call,
                    "name": result.name,
                    "result": text(&result.text),
                    "is_error": result.failed,
                })
            });
            results.collect()
        }
    }
}

/// Google does not bill a request that ends in an HTTP error.
fn refusal(status: u16, body: &str, key: &ApiKey) -> Result<Thought, ThinkError> {
    let reply: Json = serde_json::from_str(body).unwrap_or_default();
    let fault = Fault::read(&reply["error"]);
    let why = explain(status, &fault, key, REFUSED);
    match stopped(&fault, &why, key) {
        Some(stop) => Ok(nothing(stop, Cost::ZERO)),
        None => Err(ThinkError::Free(failed(&format!(
            "{why}. Nothing was charged"
        )))),
    }
}

/// A fault that is the model's or the filters' doing, not a failure.
fn stopped(fault: &Fault, why: &str, key: &ApiKey) -> Option<Stop> {
    if fault.is_refusal() {
        Some(Stop::Refused(why.to_owned()))
    } else if BAD_CALLS.contains(&fault.code.as_str()) {
        let what = fault.code.replace('_', " ");
        let more = detail(&fault.message, key);
        Some(Stop::BadCall(format!("{what}{more}")))
    } else {
        None
    }
}

fn nothing(stop: Stop, cost: Cost) -> Thought {
    Thought {
        turn: ModelTurn {
            text: String::new(),
            calls: Vec::new(),
            original: "[]".into(),
        },
        stop,
        charge: Charge::Money(cost),
    }
}

fn read(body: &str, most: Cost, key: &ApiKey) -> Result<Thought, ThinkError> {
    let charged = |why: &str| {
        let why = format!("{why}. It may have been charged");
        ThinkError::MaybeCharged(failed(&why))
    };
    let reply: Json =
        serde_json::from_str(body).map_err(|_| charged("Gemini's reply could not be read"))?;
    let cost = Usage::deserialize(&reply["usage"]).map_or(most, |usage| usage.charged(most));
    if let Some(error) = items(&reply["errors"]).next() {
        let fault = Fault::read(error);
        let why = explain(200, &fault, key, REFUSED);
        let stop = stopped(&fault, &why, key).ok_or_else(|| charged(&why))?;
        return Ok(nothing(stop, cost));
    }
    match reply["status"].as_str().unwrap_or_default() {
        "completed" | "requires_action" => {}
        "incomplete" | "requires_continuation" => return Ok(nothing(Stop::CutOff, cost)),
        status => {
            let said = detail(status, key);
            return Err(charged(&format!("Gemini did not finish its answer{said}")));
        }
    }
    let mut text = Vec::new();
    let mut calls = Vec::new();
    for step in items(&reply["steps"]) {
        match step["type"].as_str().unwrap_or_default() {
            "model_output" => {
                text.extend(items(&step["content"]).filter_map(|c| c["text"].as_str()));
            }
            "function_call" => match (step["id"].as_str(), step["name"].as_str()) {
                (Some(id), Some(name)) => calls.push(ToolCall {
                    id: id.to_owned(),
                    name: name.to_owned(),
                    input: value(&step["arguments"]),
                }),
                _ => {
                    let why = "a call came without its name or id".to_owned();
                    return Ok(nothing(Stop::BadCall(why), cost));
                }
            },
            _ => {}
        }
    }
    Ok(Thought {
        stop: if calls.is_empty() {
            Stop::Done
        } else {
            Stop::WantsTools
        },
        turn: ModelTurn {
            text: text.join("\n"),
            calls,
            original: reply["steps"].to_string(),
        },
        charge: Charge::Money(cost),
    })
}

/// The parts of the reply's `usage` that are charged for.
#[derive(Deserialize)]
struct Usage {
    total_input_tokens: u64,
    total_output_tokens: u64,
    /// Counted apart from the output.
    #[serde(default)]
    total_thought_tokens: u64,
    /// Part of the input.
    #[serde(default)]
    total_cached_tokens: u64,
    #[serde(default)]
    total_tokens: u64,
}

impl Usage {
    /// Whatever the total holds beyond the other counts is taken for input. An
    /// answer with no numbers at all is taken to cost the most.
    fn charged(&self, most: Cost) -> Cost {
        let output = self.total_output_tokens + self.total_thought_tokens;
        let input = self
            .total_input_tokens
            .max(self.total_tokens.saturating_sub(output));
        if input + output == 0 {
            return most;
        }
        let cached = self.total_cached_tokens.min(input);
        price(input - cached, cached, output)
    }
}

fn price(input: u64, cached: u64, output: u64) -> Cost {
    let total = input * INPUT + cached * CACHED + output * OUTPUT;
    Cost::micros(total.div_ceil(1_000_000))
}

fn failed(why: &str) -> PortError {
    PortError::new(THINKING, why)
}
