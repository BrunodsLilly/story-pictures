use std::{collections::VecDeque, sync::Mutex};

use domain::Cost;
use ports::{
    driven::{PortError, PortResult, ThinkError, Thinker},
    thinking::{Charge, ModelTurn, Stop, ThinkRequest, Thought, ToolCall, Value},
};

/// What a [`ScriptedThinker`] answers to one request.
#[derive(Debug, Clone, PartialEq)]
pub enum Line {
    Says(String),
    /// Each tool's name, and what it is given.
    Calls(Vec<(&'static str, Value)>),
    /// Answers with nothing to use.
    Stops(Stop),
    /// Never answers.
    Fails(ThinkError),
}

/// Gives prepared answers, one for each request, and remembers the requests.
/// After the last one it fails.
pub struct ScriptedThinker {
    most: Charge,
    charge: Charge,
    lines: Mutex<VecDeque<Line>>,
    requests: Mutex<Vec<ThinkRequest>>,
}

impl ScriptedThinker {
    pub fn new(lines: Vec<Line>) -> Self {
        Self {
            most: Charge::Money(Cost::ZERO),
            charge: Charge::Money(Cost::ZERO),
            lines: Mutex::new(lines.into()),
            requests: Mutex::default(),
        }
    }

    /// Each answer costs this, and says beforehand that it may cost `most`.
    pub fn costing(mut self, cost: Cost, most: Cost) -> Self {
        (self.charge, self.most) = (Charge::Money(cost), Charge::Money(most));
        self
    }

    /// Answers are covered by a plan, as far as it knows beforehand.
    pub fn on_a_plan(mut self) -> Self {
        (self.charge, self.most) = (Charge::Plan, Charge::Plan);
        self
    }

    /// Each answer turns out to be charged like this, whatever it said before.
    pub fn charging(mut self, charge: Charge) -> Self {
        self.charge = charge;
        self
    }

    /// Every request that arrived, also those that failed.
    pub fn requests(&self) -> Vec<ThinkRequest> {
        self.requests.lock().expect("a test panicked").clone()
    }
}

impl Thinker for ScriptedThinker {
    fn model(&self) -> &str {
        "scripted"
    }

    fn ready(&self) -> PortResult<()> {
        Ok(())
    }

    fn most(&self, _request: &ThinkRequest) -> Charge {
        self.most
    }

    fn think(&self, request: &ThinkRequest) -> Result<Thought, ThinkError> {
        let mut requests = self.requests.lock().expect("a test panicked");
        requests.push(request.clone());
        let number = requests.len();
        let line = self.lines.lock().expect("a test panicked").pop_front();
        let (text, calls, stop) = match line {
            Some(Line::Says(text)) => (text, Vec::new(), Stop::Done),
            Some(Line::Calls(calls)) => (String::new(), calls, Stop::WantsTools),
            Some(Line::Stops(stop)) => (String::new(), Vec::new(), stop),
            Some(Line::Fails(error)) => return Err(error),
            None => {
                let over = PortError::new("thinking", "the script has no more lines");
                return Err(ThinkError::Free(over));
            }
        };
        let calls = (1..).zip(calls).map(|(i, (name, input))| ToolCall {
            id: format!("call-{number}-{i}"),
            name: name.to_owned(),
            input,
        });
        Ok(Thought {
            turn: ModelTurn {
                text,
                calls: calls.collect(),
                original: format!("turn {number}"),
            },
            stop,
            charge: self.charge,
        })
    }
}

#[cfg(test)]
mod tests {
    use ports::contract::Reply;

    use super::*;

    #[test]
    fn the_scripted_thinker_meets_the_contract() {
        let paid = |cost, most| {
            move |thinker: ScriptedThinker| thinker.costing(Cost::micros(cost), Cost::micros(most))
        };
        meets_the_contract(paid(0, 0));
        meets_the_contract(paid(20, 100));
        meets_the_contract(ScriptedThinker::on_a_plan);
    }

    fn meets_the_contract(priced: impl Fn(ScriptedThinker) -> ScriptedThinker) {
        ports::contract::thinker(&|replies| {
            let lines = replies.into_iter().map(|reply| match reply {
                Reply::Says(text) => Line::Says(text),
                Reply::Calls(calls) => {
                    Line::Calls(calls.into_iter().map(|c| ("count", c.input)).collect())
                }
                Reply::CutOff => Line::Stops(Stop::CutOff),
                Reply::Refuses => Line::Stops(Stop::Refused("no".into())),
                Reply::BadCall => Line::Stops(Stop::BadCall("no".into())),
                Reply::Lost => {
                    let lost = PortError::new("thinking", "the line broke");
                    Line::Fails(ThinkError::MaybeCharged(lost))
                }
            });
            Box::new(priced(ScriptedThinker::new(lines.collect())))
        });
    }
}
