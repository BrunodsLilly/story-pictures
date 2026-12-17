use std::fmt::Display;

use domain::{
    ApiKey, Attempt, Audience, Block, Cost, Image, NewAttempt, PictureName, Provider, SceneId,
    Session, Sheet, SizeLimit, Slug, Story,
};

use crate::thinking::{Charge, ThinkRequest, Thought};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct PortError(String);

impl PortError {
    pub fn new(doing: &str, cause: impl Display) -> Self {
        Self(format!("{doing}: {cause}"))
    }
}

pub type PortResult<T> = Result<T, PortError>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaintRequest {
    pub prompt: String,
    /// In the order the prompt numbers them.
    pub sheets: Vec<Image>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Painting {
    pub image: Image,
    pub cost: Cost,
}

pub trait Painter: Send + Sync {
    fn model(&self) -> &str;
    /// Fails if it could not draw at all, such as when it has no key. Sends
    /// nothing and costs nothing.
    fn ready(&self) -> PortResult<()>;
    /// What one picture should cost, before it is drawn.
    fn estimate(&self, sheets: usize) -> Cost;
    /// The most one sheet should be, so that a request with every sheet a scene
    /// may have still fits.
    fn sheet_limit(&self) -> SizeLimit;
    /// The most sheets one request may have. A scene with more is refused before
    /// it has a price.
    fn most_sheets(&self) -> usize;
    /// Asks once. Never tries again by itself, because the first try may have
    /// been charged.
    fn paint(&self, request: &PaintRequest) -> PortResult<Painting>;
}

/// A question to a language model that brought no answer.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ThinkError {
    /// It surely cost nothing.
    #[error(transparent)]
    Free(PortError),
    /// It may have been charged.
    #[error(transparent)]
    MaybeCharged(PortError),
}

/// A language model that can use tools.
pub trait Thinker: Send + Sync {
    fn model(&self) -> &str;
    /// Fails if it could not think at all, and says why: it has no key, nobody is
    /// signed in, its program is missing, or it does not exist on this device.
    /// Sends nothing and costs nothing.
    fn ready(&self) -> PortResult<()>;
    /// What the answer can cost at the very most: no real one may cost more. The
    /// spending limit rests on this, so when in doubt it is too high, and it is a
    /// plan only if nothing can be billed beside the plan. Sends nothing.
    fn most(&self, request: &ThinkRequest) -> Charge;
    /// Asks once, for one turn. Never tries again by itself, because the first
    /// try may have been charged. A plan that is used up is a failure.
    fn think(&self, request: &ThinkRequest) -> Result<Thought, ThinkError>;
}

/// Keeps API keys out of files, logs and the library, one for each provider.
/// Each app brings its own: the Mac has the Keychain.
pub trait KeyStore: Send + Sync {
    /// Replaces any earlier key of this provider, and no other.
    fn save(&self, provider: &Provider, key: &ApiKey) -> PortResult<()>;
    fn load(&self, provider: &Provider) -> PortResult<Option<ApiKey>>;
}

/// Who works when the person names nobody, by the names that `bootstrap` gives
/// them. Not a yes to anything, and never a key.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SavedChoices {
    pub painter: Option<String>,
    pub thinker: Option<String>,
}

pub trait ChoiceStore: Send + Sync {
    /// Replaces both.
    fn save(&self, choices: &SavedChoices) -> PortResult<()>;
    /// Nobody, if nothing was ever saved. Fails if it cannot be read: a choice
    /// must not get lost without a word.
    fn load(&self) -> PortResult<SavedChoices>;
}

pub trait Shrinker: Send + Sync {
    /// A smaller copy that fits the limit, or None if the picture already does.
    /// A drawing (SVG) has no pixels to lose, so it always fits.
    fn shrink(&self, image: &Image, limit: SizeLimit) -> PortResult<Option<Image>>;
}

pub trait Library: Send + Sync {
    /// Adds or updates the story and its subjects. Never removes a subject.
    fn save_story(&self, story: &Story) -> PortResult<()>;
    fn story(&self, story: &Slug) -> PortResult<Option<Story>>;
    /// Replaces the session's scenes and removed scenes. Attempts are kept, and
    /// those of a renamed scene move from its first id to its second, which must
    /// have none. All of it happens or nothing does.
    fn save_session(
        &self,
        story: &Slug,
        session: &Session,
        renamed: &[(SceneId, SceneId)],
    ) -> PortResult<()>;
    fn session(&self, story: &Slug, session: u32) -> PortResult<Option<Session>>;
    /// Sets the subject's current sheet.
    fn save_sheet(&self, story: &Slug, sheet: &Sheet) -> PortResult<()>;
    fn sheets(&self, story: &Slug) -> PortResult<Vec<Sheet>>;
    /// Approves the subject's sheet if it is still this file, in one step.
    /// Returns false, changing nothing, if it is not.
    fn approve_sheet(&self, story: &Slug, subject: &Slug, file: &PictureName) -> PortResult<bool>;
    /// Numbers the attempt within its scene and makes it the chosen one.
    fn add_attempt(&self, story: &Slug, session: u32, attempt: NewAttempt) -> PortResult<Attempt>;
    /// In order of scene id, then attempt.
    fn attempts(&self, story: &Slug, session: u32) -> PortResult<Vec<Attempt>>;
    /// Returns false, changing nothing, if there is no such attempt.
    fn choose(&self, story: &Slug, session: u32, scene: &SceneId, attempt: u32)
    -> PortResult<bool>;
}

pub trait PictureStore: Send + Sync {
    /// Saves under `hint` plus the right extension, or a free name close to it.
    /// Never overwrites.
    fn save(&self, hint: &str, image: &Image) -> PortResult<PictureName>;
    fn load(&self, name: &PictureName) -> PortResult<Image>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookletPage {
    pub number: u32,
    pub cue: String,
    /// The page in the paper book.
    pub page: Option<u32>,
    /// What is read while the picture is shown. Empty for a picture alone.
    pub words: Vec<Block>,
    pub picture: Image,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Booklet {
    pub title: String,
    pub session: u32,
    /// Very few words need large letters.
    pub audience: Audience,
    pub pages: Vec<BookletPage>,
}

/// Each is one document that needs no other file and no network.
pub trait BookletRenderer: Send + Sync {
    /// For US Letter paper, landscape.
    fn print(&self, booklet: &Booklet) -> PortResult<String>;
    /// For a phone or a computer: one picture at a time.
    fn screen(&self, booklet: &Booklet) -> PortResult<String>;
}
