//! Types and rules. No network, no disk, no knowledge of any adapter.

mod cast;
mod image;
mod story;
mod values;

pub use cast::{CastMember, MAX_CHARACTERS, MAX_SHEETS, cast};
pub use image::{Image, ImageFormat};
pub use story::{Attempt, NewAttempt, Scene, Session, Sheet, Story, Subject, SubjectKind};
pub use values::{Cost, PictureName, Slug};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DomainError {
    #[error("'{0}' is not a valid short name: use lowercase letters, digits and hyphens")]
    BadSlug(String),
    #[error("'{0}' is not a valid picture name")]
    BadPictureName(String),
    #[error("{0} is empty")]
    Empty(String),
    #[error("{0} appears more than once")]
    Duplicate(String),
    #[error("scene {scene} uses '{subject}', which the story does not describe")]
    UnknownSubject { scene: u32, subject: Slug },
    #[error("scene {scene} features {count} characters; the most is {MAX_CHARACTERS}")]
    TooManyCharacters { scene: u32, count: usize },
    #[error("scene {scene} needs {count} sheets; the most is {MAX_SHEETS}")]
    TooManySheets { scene: u32, count: usize },
    #[error("scene {scene}: {subject} has no sheet yet")]
    MissingSheet { scene: u32, subject: Slug },
    #[error("scene {scene}: the sheet for {subject} is not approved yet")]
    UnapprovedSheet { scene: u32, subject: Slug },
}
