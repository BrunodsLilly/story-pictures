//! Driving ports for what only a person may do. They are apart from
//! `ports::driving` so that a crate that runs an AI agent cannot even name them:
//! `xtask` keeps this crate, and those that could hand these ports on, out of it.
//! A screen calls them when the person acts, never because an agent asked.

use domain::{PictureName, Slug};
use ports::driving::AppResult;

pub trait ApproveSheets: Send + Sync {
    /// Approves the picture the person looked at. If another has taken its place
    /// as the subject's sheet, it fails and approves nothing.
    fn approve(&self, story: &Slug, subject: &Slug, seen: &PictureName) -> AppResult<()>;
}

pub trait KeepKey: Send + Sync {
    /// Stores the painter's API key, replacing any earlier one.
    fn keep(&self, key: &str) -> AppResult<()>;
}
