//! Driving ports for what only a person may do. They are apart from
//! `ports::driving` so that a crate that runs an AI agent cannot even name them:
//! `xtask` keeps this crate, and those that could hand these ports on, out of it.
//! A screen calls them when the person acts, never because an agent asked.

use domain::{Cost, PictureName, Provider, Slug};
use ports::driving::{AppResult, QuoteId, RunId, ThinkingLimit};

pub trait AcceptCost: Send + Sync {
    /// Says yes to a quote from `DrawScenes::plan`, so that each of its scenes may
    /// be drawn once. `cost` is the price the person saw; another than the quoted
    /// one is refused. A free quote needs a yes too, which a screen may give
    /// without asking.
    fn accept_cost(&self, quote: &QuoteId, cost: Cost) -> AppResult<()>;
}

pub trait AllowThinking: Send + Sync {
    /// Says how much the agent's thinking may take in this run, in all: what was
    /// spent so far counts. It replaces the earlier limit. It never pays for a
    /// picture: those have quotes of their own.
    fn allow(&self, run: &RunId, limit: ThinkingLimit) -> AppResult<()>;
}

pub trait AllowChanges: Send + Sync {
    /// Says that the person has asked for something in this run, in words of their
    /// own. From then on the run may change looks that have approved sheets. A
    /// screen calls it with every `MakeBook::say`, and at no other time.
    fn allow_changes(&self, run: &RunId) -> AppResult<()>;
}

pub trait ApproveSheets: Send + Sync {
    /// Approves the picture the person looked at. If another has taken its place
    /// as the subject's sheet, it fails and approves nothing.
    fn approve(&self, story: &Slug, subject: &Slug, seen: &PictureName) -> AppResult<()>;
}

pub trait KeepKey: Send + Sync {
    /// Stores the provider's API key, replacing any earlier one of theirs.
    fn keep(&self, provider: &Provider, key: &str) -> AppResult<()>;
}
