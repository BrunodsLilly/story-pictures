//! Driving ports for what only a person may do. They are apart from
//! `ports::driving` so that a crate that runs an AI agent cannot even name them:
//! `xtask` keeps this crate, and those that could hand these ports on, out of it.
//! A screen calls them when the person acts, never because an agent asked.

use domain::Slug;
use ports::driving::AppResult;

pub trait ApproveSheets: Send + Sync {
    fn approve(&self, story: &Slug, subject: &Slug) -> AppResult<()>;
}

pub trait KeepKey: Send + Sync {
    /// Stores the painter's API key, replacing any earlier one.
    fn keep(&self, key: &str) -> AppResult<()>;
}
