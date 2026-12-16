use domain::{Attempt, Cost, DomainError, Image, PictureName, Session, Slug, Story};

use crate::driven::PortError;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AppError {
    #[error(transparent)]
    Rule(#[from] DomainError),
    #[error(transparent)]
    Outside(#[from] PortError),
    #[error("there is no {0}")]
    NotFound(String),
    #[error("not drawn yet: {}", list(.0))]
    NotDrawn(Vec<u32>),
    #[error("no painter was chosen")]
    NoPainter,
    #[error("the sheet for {subject} cannot be opened. Nothing was sent ({cause})")]
    UnusableSheet { subject: Slug, cause: PortError },
    #[error("not a PNG, JPEG or WebP picture")]
    NotAPicture,
}

pub type AppResult<T> = Result<T, AppError>;

fn list(scenes: &[u32]) -> String {
    let numbers: Vec<_> = scenes.iter().map(|n| format!("scene {n}")).collect();
    numbers.join(", ")
}

/// A story and one session written by hand.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draft {
    pub story: Story,
    pub session: Session,
    pub sheets: Vec<(Slug, Image)>,
}

pub trait ImportStory: Send + Sync {
    /// Returns the subjects whose sheets still need approval.
    fn import(&self, draft: Draft) -> AppResult<Vec<Slug>>;
}

pub trait PrepareSheets: Send + Sync {
    fn approve(&self, story: &Slug, subject: &Slug) -> AppResult<()>;
}

pub trait KeepKey: Send + Sync {
    /// Stores the painter's API key, replacing any earlier one.
    fn keep(&self, key: &str) -> AppResult<()>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Selection {
    /// Scenes with no picture yet.
    Missing,
    /// One scene, again if it already has a picture.
    Scene(u32),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrawPlan {
    pub scenes: Vec<u32>,
    pub cost: Cost,
    /// Scenes whose words changed after their chosen picture was drawn: the
    /// moment, its subjects or the style, not the app's own wording.
    pub outdated: Vec<u32>,
}

pub trait DrawScenes: Send + Sync {
    /// Checks every rule and that the painter is ready, and adds up the cost.
    /// Draws nothing. Like `draw`, fails if the app was started without a painter.
    fn plan(&self, story: &Slug, session: u32, selection: Selection) -> AppResult<DrawPlan>;
    /// Draws one scene, so the caller can show progress between scenes.
    fn draw(&self, story: &Slug, session: u32, scene: u32) -> AppResult<Attempt>;
    fn choose(&self, story: &Slug, session: u32, scene: u32, attempt: u32) -> AppResult<()>;
}

/// What to give another app so that it draws one scene.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HandPrompt {
    pub scene: u32,
    pub prompt: String,
    /// In the order the prompt numbers them.
    pub sheets: Vec<PictureName>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HandPlan {
    pub scenes: Vec<HandPrompt>,
    /// See [`DrawPlan::outdated`].
    pub outdated: Vec<u32>,
}

/// For pictures the user makes in another app. Needs no painter.
pub trait DrawByHand: Send + Sync {
    /// Checks the same rules as drawing.
    fn prompts(&self, story: &Slug, session: u32, selection: Selection) -> AppResult<HandPlan>;
    /// Adds a finished picture file as the scene's newest attempt and chooses
    /// it. It counts as drawn from the scene's current words.
    fn accept(&self, story: &Slug, session: u32, scene: u32, file: Vec<u8>) -> AppResult<Attempt>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FinishedBooklet {
    pub document: String,
    pub pages: usize,
    /// See [`DrawPlan::outdated`].
    pub outdated: Vec<u32>,
}

pub trait MakeBooklet: Send + Sync {
    fn make(&self, story: &Slug, session: u32) -> AppResult<FinishedBooklet>;
}
