//! Dictation shortcuts and focus-bound insertion used by the native desktop.
//! Creating the controller or reading preferences has no global side effects.
#![deny(unsafe_code)]

use serde::{Deserialize, Serialize};

#[cfg(test)]
mod tests;

mod keys;
mod meeting;
#[allow(unsafe_code)]
mod priority;
mod shortcut;
mod worker;
pub use keys::{Action, Keys};
pub use meeting::{MeetingAction, MeetingKeys};
pub use priority::{PrivacyPane, key_privacy_pane, regular_instance};
pub use shortcut::{PLATFORM, Platform, collide};
pub use worker::{probe, probe_issue};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Invalid keyboard shortcut")]
    Shortcut,
    #[error("Each action needs a different shortcut")]
    Conflict,
    #[error("Shortcut unavailable: {0}")]
    Unavailable(String),
    #[error("The insertion target is no longer available")]
    Miss,
    #[error("Keyboard helper unavailable")]
    Helper,
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Insertion {
    #[default]
    Instant,
    Animated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Issue {
    Accessibility,
    Input,
    Failed,
}

/// A focused field remembered inside a specific helper process. Deliberately
/// single-use, with no public constructor, serialization, or raw window handle.
#[derive(Debug, PartialEq, Eq)]
pub struct Target {
    generation: u64,
    id: u32,
}

/// Receipt for a single submission. Cannot be used as a new insertion target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeliveryId {
    generation: u64,
    id: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InsertionIssue {
    Focus,
    Modifier,
    Clipboard,
    Delivery,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Event {
    Ready,
    Denied(Issue),
    Down(Target),
    Toggle(Target),
    Up(Option<Target>),
    Cancel,
    Closed,
    Miss(InsertionIssue),
    Delivery(DeliveryId, std::result::Result<(), InsertionIssue>),
    Captured(Option<String>),
}
