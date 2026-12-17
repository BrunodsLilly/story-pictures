//! Thinks with Grok 4.7, keeping the conversation here and not at xAI:
//! <https://docs.grok.com/developers/rest-api-reference/inference/responses> and
//! <https://docs.grok.com/developers/advanced-api-usage/troubleshooting-reasoning>,
//! checked 2026-12-16.

use std::{
    hash::{DefaultHasher, Hash, Hasher},
    sync::Arc,
    time::Duration,
};

use domain::{ApiKey, Cost};
use https::{
    Wire, detail,
    json::{events, items, object, value},
};
use ports::{
    driven::{KeyStore, PortError, PortResult, ThinkError, Thinker},
    thinking::{Charge, ModelTurn, Stop, ThinkRequest, Thought, ToolCall, Turn},
};
use serde_json::{Value as Json, json};

use crate::{XAI, charged, explain, message};

const THINKING: &str = "thinking with Grok";
const MODEL: &str = "grok-4.7";
/// Below xAI's default of `high`, which costs more. The app checks what the model
/// writes, so a slip costs one more turn. It cannot be turned off.
const EFFORT: &str = "medium";
/// xAI's own examples wait this long and longer, and advise at least 15 minutes.
/// The answer is streamed, so it cannot be lost to a silent line.
const TIMEOUT: Duration = Duration::from_secs(30 * 60);

/// Millionths of a dollar for a million tokens, checked 2026-12-16:
/// <https://docs.grok.com/developers/pricing>
struct Prices {
    input: u64,
    /// Part of the input that xAI still had from an earlier request.
    cached: u64,
    /// What it writes, and its hidden thinking.
    output: u64,
}
const SHORT: Prices = Prices {
    input: 2_000_000,
    cached: 500_000,
    output: 6_000_000,
};
/// For everything in a request whose input has `LONG_FROM` tokens.
const LONG: Prices = Prices {
    input: 4_000_000,
    cached: 1_000_000,
    output: 12_000_000,
};
const LONG_FROM: u64 = 200_000;
/// Room for what xAI adds to a request by itself. Its own examples show over
/// 1,000 tokens for one sentence.
const HIDDEN: u64 = 10_000;
/// All that can go in and come out of one request:
/// <https://docs.grok.com/developers/grok-4-7>
const WINDOW: u64 = 500_000;

pub struct GrokThinker(Wire);

impl GrokThinker {
    pub fn new(keys: Arc<dyn KeyStore>) -> Self {
        Self(Wire::new(&XAI, keys).waiting(TIMEOUT))
    }

    /// Sends requests, and the key with them, somewhere other than xAI.
    pub fn at(self, base_url: &str) -> Self {
        Self(self.0.at(base_url))
    }

    pub fn waiting(self, timeout: Duration) -> Self {
        Self(self.0.waiting(timeout))
    }
}

impl Thinker for GrokThinker {
    fn model(&self) -> &str {
        MODEL
    }

    fn ready(&self) -> PortResult<()> {
        self.0.key(THINKING).map(|_| ())
    }

    /// xAI has no limit for an answer that covers the hidden thinking or the input
    /// of tools: `max_output_tokens` is for the visible words alone. What does
    /// limit it is the window, which holds the input and the output. Output is the
    /// dearer of the two, so this is a whole window of it. That is far above any
    /// real answer, and above the fee for a request that breaks the usage rules.
    fn most(&self, request: &ThinkRequest) -> Charge {
        Charge::Money(most(request))
    }

    fn think(&self, request: &ThinkRequest) -> Result<Thought, ThinkError> {
        let key = self.0.key(THINKING).map_err(ThinkError::Free)?;
        let sent = body(request).to_string();
        let reply = self.0.post("/v1/responses", key, sent, "The answer");
        let reply = reply.map_err(|none| none.while_thinking(THINKING))?;
        if reply.status == 200 {
            return read(&reply.text, most(request), key);
        }
        let (why, free) = explain(reply.status, &reply.text, key);
        Err(if free {
            ThinkError::Free(failed(&why))
        } else {
            ThinkError::MaybeCharged(failed(&why))
        })
    }
}

/// Counts every byte sent as a token, and the earlier answers also as they were
/// counted then, because their hidden thinking goes back in another form.
fn most(request: &ThinkRequest) -> Cost {
    let sent = body(request).to_string().len() as u64;
    let written = request.turns.iter().map(|turn| match turn {
        Turn::Model(turn) => original(&turn.original)["output_tokens"].as_u64(),
        Turn::Person(_) | Turn::Results(_) => None,
    });
    let input = sent + HIDDEN + written.flatten().sum::<u64>();
    price(input, 0, 0, WINDOW)
}

/// `input` only says which prices hold.
fn price(input: u64, fresh: u64, cached: u64, output: u64) -> Cost {
    let prices = if input < LONG_FROM { SHORT } else { LONG };
    let total = fresh * prices.input + cached * prices.cached + output * prices.output;
    Cost::micros(total.div_ceil(1_000_000))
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
        "instructions": request.instructions,
        "input": request.turns.iter().flat_map(input).collect::<Vec<_>>(),
        "tools": tools.collect::<Vec<_>>(),
        "tool_choice": "auto",
        "reasoning": {"effort": EFFORT},
        "max_output_tokens": request.most_output,
        // Otherwise xAI keeps the conversation for 30 days.
        "store": false,
        // The hidden thinking, locked, so that it can be sent back.
        "include": ["reasoning.encrypted_content"],
        "prompt_cache_key": conversation(request),
        // The other ones cost more.
        "service_tier": "default",
        "stream": true,
    })
}

/// The same for every request of one conversation, so that xAI finds what it still
/// has of the earlier ones.
fn conversation(request: &ThinkRequest) -> String {
    let mut hasher = DefaultHasher::new();
    request.instructions.hash(&mut hasher);
    if let Some(Turn::Person(said)) = request.turns.first() {
        said.hash(&mut hasher);
    }
    format!("{:016x}", hasher.finish())
}

fn input(turn: &Turn) -> Vec<Json> {
    match turn {
        Turn::Person(said) => vec![json!({"role": "user", "content": said})],
        // Written by `read`, below. It must go back whole and in order.
        Turn::Model(turn) => {
            let mut original = original(&turn.original);
            match original["output"].take() {
                Json::Array(output) => output,
                _ => Vec::new(),
            }
        }
        Turn::Results(results) => {
            let results = results.iter().map(|result| {
                // There is no field for it.
                let before = if result.failed { "Failed: " } else { "" };
                json!({
                    "type": "function_call_output",
                    "call_id": result.call,
                    "output": format!("{before}{}", result.text),
                })
            });
            results.collect()
        }
    }
}

fn original(kept: &str) -> Json {
    serde_json::from_str(kept).unwrap_or_default()
}

fn read(body: &str, most: Cost, key: &ApiKey) -> Result<Thought, ThinkError> {
    let lost = |why: &str| {
        let why = format!("{why}. It may have been charged");
        ThinkError::MaybeCharged(failed(&why))
    };
    let events = events(body).ok_or_else(|| lost("Grok's reply could not be read"))?;
    // The last event holds the whole answer.
    let last = events.last().unwrap_or(&Json::Null);
    let (reply, usage) = (&last["response"], &last["response"]["usage"]);
    let cost = charged(usage).unwrap_or_else(|| counted(usage, most));
    let nothing = |stop| {
        Ok(Thought {
            turn: ModelTurn {
                text: String::new(),
                calls: Vec::new(),
                original: "{}".into(),
            },
            stop,
            charge: Charge::Money(cost),
        })
    };
    let refused = |why: &str| {
        let said = detail(why, key);
        nothing(Stop::Refused(format!("Grok refused this text{said}")))
    };
    match last["type"].as_str().unwrap_or_default() {
        "response.completed" => {}
        "response.incomplete" => {
            return match reply["incomplete_details"]["reason"].as_str() {
                Some("content_filter") => refused("its content filter"),
                _ => nothing(Stop::CutOff),
            };
        }
        "response.failed" | "error" => {
            let error = [&reply["error"], &last["error"], last].map(message);
            let said = error.into_iter().find(|m| !m.is_empty());
            let said = detail(said.unwrap_or_default(), key);
            return Err(lost(&format!("Grok did not finish its answer{said}")));
        }
        _ => return Err(lost("Grok's answer broke off")),
    }
    let mut text = Vec::new();
    let mut calls = Vec::new();
    for item in items(&reply["output"]) {
        match item["type"].as_str().unwrap_or_default() {
            "message" => {
                for part in items(&item["content"]) {
                    if let Some(why) = part["refusal"].as_str() {
                        return refused(why);
                    }
                    text.extend(part["text"].as_str());
                }
            }
            "function_call" => {
                let (Some(id), Some(name)) = (item["call_id"].as_str(), item["name"].as_str())
                else {
                    let why = "a call came without its name or id".to_owned();
                    return nothing(Stop::BadCall(why));
                };
                let input = item["arguments"].as_str().unwrap_or_default();
                let Ok(input) = serde_json::from_str(input) else {
                    return nothing(Stop::BadCall("its input is not JSON".into()));
                };
                calls.push(ToolCall {
                    id: id.to_owned(),
                    name: name.to_owned(),
                    input: value(&input),
                });
            }
            _ => {}
        }
    }
    let original = json!({"output": reply["output"], "output_tokens": usage["output_tokens"]});
    Ok(Thought {
        stop: if calls.is_empty() {
            Stop::Done
        } else {
            Stop::WantsTools
        },
        turn: ModelTurn {
            text: text.join("\n"),
            calls,
            original: original.to_string(),
        },
        charge: Charge::Money(cost),
    })
}

/// For a reply that does not say what it cost. Whatever the total holds beyond
/// the input is taken for output. With no numbers it is taken to cost the most.
fn counted(usage: &Json, most: Cost) -> Cost {
    let count = |count: &Json| count.as_u64().unwrap_or_default();
    let input = count(&usage["input_tokens"]);
    if input == 0 {
        return most;
    }
    let total = count(&usage["total_tokens"]);
    let output = count(&usage["output_tokens"]).max(total.saturating_sub(input));
    let cached = count(&usage["input_tokens_details"]["cached_tokens"]).min(input);
    price(input, input - cached, cached, output)
}

fn failed(why: &str) -> PortError {
    PortError::new(THINKING, why)
}
