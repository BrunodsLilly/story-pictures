use domain::{
    Attempt, Cost, DomainError, Image, PictureName, RemovedScene, Scene, SceneId, SceneName,
    SceneRef, Sheet, Slug, Story, WrittenScene,
};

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
    NotDrawn(Vec<SceneName>),
    #[error("no painter was chosen")]
    NoPainter,
    #[error("the sheet for {subject} cannot be opened. Nothing was sent ({cause})")]
    UnusableSheet { subject: Slug, cause: PortError },
    #[error(
        "the sheet for {0} is not the one that was looked at any more. Look at the new one \
         before approving it. Nothing was approved"
    )]
    SheetReplaced(Slug),
    #[error("not a PNG, JPEG or WebP picture")]
    NotAPicture,
}

pub type AppResult<T> = Result<T, AppError>;

fn list(scenes: &[SceneName]) -> String {
    let numbers = scenes.iter().map(|s| format!("scene {}", s.number));
    numbers.collect::<Vec<_>>().join(", ")
}

/// A story and one session written by hand.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draft {
    pub story: Story,
    pub session: u32,
    /// Every scene of the session, in order.
    pub scenes: Vec<WrittenScene>,
    pub sheets: Vec<(Slug, Image)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Imported {
    /// Every scene of the session, in order.
    pub scenes: Vec<SceneName>,
    /// Those the session did not have before.
    pub added: Vec<SceneName>,
    /// Scenes with pictures that are no longer in the session. Their pictures
    /// are kept.
    pub removed: Vec<SceneId>,
    /// Subjects whose sheets still need approval.
    pub unapproved: Vec<Slug>,
}

pub trait ImportStory: Send + Sync {
    /// Adds the session, or replaces its list of scenes. Pictures stay with
    /// their own scene: see [`domain::match_scenes`]. If it cannot tell which
    /// scene is which, it fails and changes nothing.
    fn import(&self, draft: Draft) -> AppResult<Imported>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SceneState {
    pub scene: Scene,
    /// In order. At most one is chosen.
    pub attempts: Vec<Attempt>,
    /// See [`DrawPlan::outdated`].
    pub outdated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionState {
    pub title: String,
    /// In order.
    pub scenes: Vec<SceneState>,
    /// Scenes no longer in the session whose pictures are kept.
    pub removed: Vec<RemovedScene>,
}

pub trait ShowScenes: Send + Sync {
    fn scenes(&self, story: &Slug, session: u32) -> AppResult<SessionState>;
}

pub trait ShowSheets: Send + Sync {
    /// The subject's sheet as it is now, for the user to look at.
    fn sheet(&self, story: &Slug, subject: &Slug) -> AppResult<Sheet>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Selection {
    /// Scenes with no picture yet.
    Missing,
    /// One scene, again if it already has a picture.
    Scene(SceneRef),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrawPlan {
    pub scenes: Vec<SceneName>,
    pub cost: Cost,
    /// Scenes whose words changed after their chosen picture was drawn: the
    /// moment, its subjects or the style, not the app's own wording.
    pub outdated: Vec<SceneName>,
}

/// A picture that was just added, and the scene it went to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewPicture {
    pub scene: SceneName,
    pub attempt: Attempt,
}

/// A number means the scene that stands there now. Between a plan and a later
/// call, use the id, because scenes may have moved.
pub trait DrawScenes: Send + Sync {
    /// Checks every rule and that the painter is ready, and adds up the cost.
    /// Draws nothing. Like `draw`, fails if the app was started without a painter.
    fn plan(&self, story: &Slug, session: u32, selection: Selection) -> AppResult<DrawPlan>;
    /// Draws one scene, so the caller can show progress between scenes.
    fn draw(&self, story: &Slug, session: u32, scene: &SceneRef) -> AppResult<NewPicture>;
    /// Returns the scene whose picture it is.
    fn choose(
        &self,
        story: &Slug,
        session: u32,
        scene: &SceneRef,
        attempt: u32,
    ) -> AppResult<SceneName>;
}

/// What to give another app so that it draws one scene.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HandPrompt {
    pub scene: SceneName,
    pub prompt: String,
    /// In the order the prompt numbers them.
    pub sheets: Vec<PictureName>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HandPlan {
    pub scenes: Vec<HandPrompt>,
    /// See [`DrawPlan::outdated`].
    pub outdated: Vec<SceneName>,
}

/// For pictures the user makes in another app. Needs no painter.
pub trait DrawByHand: Send + Sync {
    /// Checks the same rules as drawing.
    fn prompts(&self, story: &Slug, session: u32, selection: Selection) -> AppResult<HandPlan>;
    /// Adds a finished picture file as the scene's newest attempt and chooses
    /// it. It counts as drawn from the scene's current words.
    fn accept(
        &self,
        story: &Slug,
        session: u32,
        scene: &SceneRef,
        file: Vec<u8>,
    ) -> AppResult<NewPicture>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edition {
    /// For US Letter paper, landscape.
    Print,
    /// For a phone or a computer.
    Screen,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BookletOrder {
    pub edition: Edition,
    /// Whether to show the words of the scenes that have any.
    pub words: bool,
}

/// One HTML page that needs no other file and no network.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FinishedBooklet {
    pub document: String,
    pub pages: usize,
    /// See [`DrawPlan::outdated`].
    pub outdated: Vec<SceneName>,
}

pub trait MakeBooklet: Send + Sync {
    fn make(&self, story: &Slug, session: u32, order: BookletOrder) -> AppResult<FinishedBooklet>;
}
