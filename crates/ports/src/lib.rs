//! The edges of the app. `driving`: what a user can ask for, called by the
//! command line, web and iPhone apps. `driven`: what the app needs from outside.

pub mod driven;
pub mod driving;

#[cfg(feature = "testing")]
pub mod contract;
