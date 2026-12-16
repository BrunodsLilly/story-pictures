//! The edges of the app. `driving`: what a user can ask for, called by the
//! command line, web and iPhone apps, and safe in the hands of an AI agent: what
//! only a person may do is in the crate `person`. `driven`: what the app needs
//! from outside.

pub mod driven;
pub mod driving;

#[cfg(feature = "testing")]
pub mod contract;
