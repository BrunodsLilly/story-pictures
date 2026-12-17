//! Puts Claude's streamed answer together, or says in one line what went wrong:
//! <https://platform.claude.com/docs/en/build-with-claude/streaming> and
//! <https://platform.claude.com/docs/en/api/errors>, checked 2026-12-16.

use domain::{ApiKey, Cost};
use https::{
    detail,
    json::{events, value},
};
use ports::{
    driven::ThinkError,
    thinking::{Charge, ModelTurn, Stop, Thought, ToolCall},
};
use serde::Deserialize;
use serde_json::{Value as Json, json};

use crate::{failed, price};

/// Everything the stream brought.
#[derive(Default)]
struct Answer {
    blocks: Vec<Json>,
    /// For each block, the input of a tool as it was written so far.
    inputs: Vec<String>,
    /// Each count is of everything so far, and the last one counts.
    usage: Json,
    stop: String,
    /// Only with `stop_reason: "refusal"`.
    why: Json,
    finished: bool,
}

pub fn read(body: &str, most: Cost, key: &ApiKey) -> Result<Thought, ThinkError> {
    let charged = |why: &str| {
        let why = format!("{why}. It may have been charged");
        ThinkError::MaybeCharged(failed(&why))
    };
    let mut answer = Answer::default();
    let events = events(body).ok_or_else(|| charged("Claude's reply could not be read"))?;
    for event in &events {
        if event["type"] == "error" {
            return Err(charged(&explain(200, &event["error"], key)));
        }
        answer.take(event);
    }
    if !answer.finished {
        return Err(charged("Claude's answer broke off"));
    }
    let cost = Usage::deserialize(&answer.usage).map_or(most, |usage| usage.charged(most));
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
    match answer.stop.as_str() {
        "end_turn" | "tool_use" | "stop_sequence" => {}
        "max_tokens" | "model_context_window_exceeded" => return nothing(Stop::CutOff),
        // Some kinds cost nothing if nothing was written, but which ones may
        // change, so each counts as what it used.
        "refusal" => {
            let field = |name: &str| detail(answer.why[name].as_str().unwrap_or_default(), key);
            let why = format!(
                "Claude's safety filters refused this text{}{}",
                field("category"),
                field("explanation")
            );
            return nothing(Stop::Refused(why));
        }
        other => {
            let said = detail(other, key);
            return Err(charged(&format!("Claude did not finish its answer{said}")));
        }
    }
    let mut text = Vec::new();
    let mut calls = Vec::new();
    for (block, written) in answer.blocks.iter_mut().zip(&answer.inputs) {
        match block["type"].as_str().unwrap_or_default() {
            "text" => text.extend(block["text"].as_str().map(str::to_owned)),
            "tool_use" => {
                let written = if written.is_empty() { "{}" } else { written };
                let Ok(input) = serde_json::from_str(written) else {
                    return nothing(Stop::BadCall("its input is not JSON".into()));
                };
                block["input"] = input;
                let (Some(id), Some(name)) = (block["id"].as_str(), block["name"].as_str()) else {
                    let why = "a call came without its name or id".to_owned();
                    return nothing(Stop::BadCall(why));
                };
                calls.push(ToolCall {
                    id: id.to_owned(),
                    name: name.to_owned(),
                    input: value(&block["input"]),
                });
            }
            _ => {}
        }
    }
    let tokens = answer.usage["output_tokens"].as_u64();
    Ok(Thought {
        stop: if calls.is_empty() {
            Stop::Done
        } else {
            Stop::WantsTools
        },
        turn: ModelTurn {
            text: text.join("\n"),
            calls,
            original: json!({"content": answer.blocks, "output_tokens": tokens}).to_string(),
        },
        charge: Charge::Money(cost),
    })
}

impl Answer {
    /// Kinds of events and blocks that are new to us are kept or passed over, so
    /// that they never lose an answer that was paid for.
    fn take(&mut self, event: &Json) {
        let last = self.blocks.last_mut().zip(self.inputs.last_mut());
        match event["type"].as_str().unwrap_or_default() {
            "message_start" => self.count(&event["message"]["usage"]),
            "content_block_start" => {
                self.blocks.push(event["content_block"].clone());
                self.inputs.push(String::new());
            }
            // Blocks come one after the other, so it is always for the last one.
            "content_block_delta" => {
                let Some((block, input)) = last else { return };
                let delta = &event["delta"];
                let more = |field: &str| delta[field].as_str().unwrap_or_default();
                match delta["type"].as_str().unwrap_or_default() {
                    "text_delta" => append(&mut block["text"], more("text")),
                    "thinking_delta" => append(&mut block["thinking"], more("thinking")),
                    "signature_delta" => append(&mut block["signature"], more("signature")),
                    "input_json_delta" => input.push_str(more("partial_json")),
                    _ => {}
                }
            }
            "message_delta" => {
                let delta = &event["delta"];
                self.stop = delta["stop_reason"].as_str().unwrap_or_default().to_owned();
                self.why = delta["stop_details"].clone();
                self.count(&event["usage"]);
            }
            "message_stop" => self.finished = true,
            _ => {}
        }
    }

    fn count(&mut self, usage: &Json) {
        for (name, count) in usage.as_object().into_iter().flatten() {
            if !count.is_null() {
                self.usage[name] = count.clone();
            }
        }
    }
}

fn append(text: &mut Json, more: &str) {
    *text = format!("{}{more}", text.as_str().unwrap_or_default()).into();
}

/// For a reply that is an HTTP error. Below 500 it was turned away before the
/// model saw it. Anthropic does not say whether the others are charged.
pub fn refusal(status: u16, body: &str, key: &ApiKey) -> ThinkError {
    let reply: Json = serde_json::from_str(body).unwrap_or_default();
    let why = explain(status, &reply["error"], key);
    if status < 500 {
        ThinkError::Free(failed(&format!("{why}. Nothing was charged")))
    } else {
        ThinkError::MaybeCharged(failed(&format!("{why}. It may have been charged")))
    }
}

fn explain(status: u16, error: &Json, key: &ApiKey) -> String {
    let kind = error["type"].as_str().unwrap_or_default();
    let what = match (status, kind) {
        (_, "authentication_error") => {
            "Anthropic rejected the API key; check it and store it again"
        }
        (_, "billing_error") => {
            "there is something wrong with the payment for this account; look in the Claude Console"
        }
        (_, "permission_error") => "Anthropic does not let this API key do this",
        (_, "request_too_large") => "this is too much for one request to Claude",
        (_, "rate_limit_error") => {
            "too many requests to Claude for now, or your spending limit at Anthropic is reached"
        }
        (500.., _) | (_, "overloaded_error" | "api_error" | "timeout_error") => {
            "Claude is having trouble or is too busy; try again later"
        }
        _ => "Anthropic did not accept the request",
    };
    let label = match kind {
        "" => format!(" [HTTP {status}]"),
        kind => format!(" [{kind}]"),
    };
    let message = error["message"].as_str().unwrap_or_default();
    format!("{what}{label}{}", detail(message, key))
}

/// The parts of `usage` that are charged for. Each token is in one of them.
#[derive(Deserialize)]
struct Usage {
    input_tokens: u64,
    #[serde(default)]
    cache_creation_input_tokens: u64,
    #[serde(default)]
    cache_read_input_tokens: u64,
    output_tokens: u64,
}

impl Usage {
    /// An answer with no numbers at all is taken to cost the most.
    fn charged(&self, most: Cost) -> Cost {
        let (input, kept) = (self.input_tokens, self.cache_creation_input_tokens);
        let cached = self.cache_read_input_tokens;
        if input + kept + cached == 0 {
            return most;
        }
        price(input, kept, cached, self.output_tokens)
    }
}
