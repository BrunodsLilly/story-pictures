//! What the app and a language model say to each other, in no provider's terms.
//! Checked on 2026-12-16 against three ways to reach one, so that any of them can
//! stand behind [`Thinker`]: Google's Interactions API, Anthropic's Messages API,
//! and a program on this computer that the person signed in to with a plan, which
//! has no key, no price for each request and no tools of ours, only a shape for
//! its answer:
//! <https://ai.google.dev/gemini-api/docs/function-calling>,
//! <https://platform.claude.com/docs/en/agents-and-tools/tool-use/handle-tool-calls>,
//! <https://code.claude.com/docs/en/headless>
//!
//! [`Thinker`]: crate::driven::Thinker

use domain::Cost;

/// What a model gives to a tool. Adapters turn their own format into this.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Nothing,
    Truth(bool),
    Number(f64),
    Text(String),
    List(Vec<Value>),
    Fields(Vec<(String, Value)>),
}

impl Value {
    pub fn field(&self, name: &str) -> Option<&Value> {
        match self {
            Self::Fields(fields) => fields.iter().find(|(n, _)| n == name).map(|(_, v)| v),
            _ => None,
        }
    }
}

/// What a tool may be given. Holds only what every provider can be told, so
/// lengths and ranges are checked by the tool itself. A model can ignore all of
/// it: whoever runs the tool checks again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Shape {
    Text,
    /// A whole number.
    Whole,
    OneOf(Vec<&'static str>),
    List(Box<Shape>),
    Fields(Vec<Field>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    pub name: &'static str,
    /// Tells the model what to put here.
    pub about: &'static str,
    pub shape: Shape,
    pub required: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tool {
    /// Lowercase letters and underscores.
    pub name: &'static str,
    /// Tells the model what it does and when to use it.
    pub about: &'static str,
    pub input: Vec<Field>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ToolCall {
    /// Ties the result to the call. Different for each call in a conversation. An
    /// adapter makes one up if its provider has none.
    pub id: String,
    pub name: String,
    pub input: Value,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolResult {
    /// The call's id and name.
    pub call: String,
    pub name: String,
    pub text: String,
    /// The tool refused or could not do it. `text` says why.
    pub failed: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ModelTurn {
    pub text: String,
    /// In the order they should run. There may be several.
    pub calls: Vec<ToolCall>,
    /// The turn as the provider sent it, in a form that only its own adapter
    /// reads. It goes back unchanged, because it can hold signed thoughts that
    /// the provider checks.
    pub original: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Turn {
    /// May follow any turn, also another of these. An adapter joins them if its
    /// provider wants turns to alternate.
    Person(String),
    Model(ModelTurn),
    /// One for each call of the model turn just before, in one go.
    Results(Vec<ToolResult>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct ThinkRequest {
    /// From the app, above anything in the conversation.
    pub instructions: String,
    pub tools: Vec<Tool>,
    /// The whole conversation, oldest first. It only ever grows at the end:
    /// providers may refuse one whose earlier turns changed.
    pub turns: Vec<Turn>,
    /// The most tokens the model may write, its hidden thinking included. Binding
    /// for a provider that is paid by the token.
    pub most_output: u32,
}

/// What an answer takes from the person.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Charge {
    /// Billed for this request. Zero only for a pretend model.
    Money(Cost),
    /// Taken from a plan that the person already pays for. There is no price, but
    /// it is not free either: the plan has limits, and other things need it too.
    Plan,
}

/// Why the model stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stop {
    /// It has said what it wanted to.
    Done,
    /// It waits for the results of its calls.
    WantsTools,
    /// It ran out of room in the middle.
    CutOff,
    /// The provider's rules stopped it. Says why, for a person.
    Refused(String),
    /// It made a call that cannot be read. Says what was wrong.
    BadCall(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Thought {
    /// Goes on the end of the conversation if `stop` is `Done` or `WantsTools`.
    /// After any other stop it is incomplete, has no calls and is left out.
    pub turn: ModelTurn,
    pub stop: Stop,
    pub charge: Charge,
}
