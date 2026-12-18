use domain::{
    Attempt, Audience, Cost, DomainError, Image, Page, PictureName, PlannedScene, RemovedScene,
    Scene, SceneId, SceneName, SceneRef, Sheet, Slug, Span, Story, Subject, WrittenScene,
};

use crate::{
    driven::PortError,
    thinking::{ThinkRequest, Thought},
};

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
    #[error(
        "this drawing has no quote that can still be used: each one pays for each of its \
         scenes once. Ask for a new quote. Nothing was sent"
    )]
    NotQuoted,
    #[error("nobody has accepted the cost of this drawing yet. Nothing was sent")]
    NotAccepted,
    #[error("the quote was {quoted}, not {accepted}. Nothing was accepted")]
    OtherCost { quoted: Cost, accepted: Cost },
    #[error(
        "the scene called {0} changed after its cost was accepted: its words, its sheets, the \
         painter or the price. Ask for a new quote. Nothing was sent"
    )]
    QuoteOutOfDate(SceneId),
    #[error(
        "{0} changed after the cost of its sheet was accepted: its description, the style, the \
         painter or the price. Ask for a new quote. Nothing was sent"
    )]
    SheetQuoteOutOfDate(Slug),
    #[error("the sheet for {subject} cannot be opened. Nothing was sent ({cause})")]
    UnusableSheet { subject: Slug, cause: PortError },
    #[error(
        "the sheet for {0} is not the one that was looked at any more. Look at the new one \
         before approving it. Nothing was approved"
    )]
    SheetReplaced(Slug),
    #[error(
        "session {session} of {story} already has other words in it. Nothing was changed. \
         Give this text another session or another story name"
    )]
    OtherWords { story: Slug, session: u32 },
    #[error(
        "session {session} of {story} is planned for a {}, and stays as it is, with its sheets and \
         pictures. Nothing was changed. For a {} too, give this text another story name",
        .saved.name(), .wanted.name()
    )]
    OtherAudience {
        story: Slug,
        session: u32,
        saved: Audience,
        wanted: Audience,
    },
    #[error(
        "these must stay as they are, because the person approved sheets that were drawn from \
         them and has asked for nothing in this run: {}. Nothing was changed. Leave them out: \
         what is left out stays", fixed(*.style, .subjects)
    )]
    LookApproved { style: bool, subjects: Vec<Slug> },
    #[error(
        "scene {scene} needs {count} reference sheets, and this painter takes at most {most} for \
         one picture. Take someone or something out of the scene, or choose another painter"
    )]
    TooManySheets {
        scene: u32,
        count: usize,
        most: usize,
    },
    #[error("no language model was chosen")]
    NoThinker,
    #[error("{0}. Nothing was sent")]
    ThinkingNotAllowed(ThinkingAsk),
    #[error("not a PNG, JPEG or WebP picture")]
    NotAPicture,
}

pub type AppResult<T> = Result<T, AppError>;

fn list(scenes: &[SceneName]) -> String {
    let numbers = scenes.iter().map(|s| format!("scene {}", s.number));
    numbers.collect::<Vec<_>>().join(", ")
}

fn fixed(style: bool, subjects: &[Slug]) -> String {
    let style = style.then_some("the style");
    let names = style.into_iter().chain(subjects.iter().map(Slug::as_str));
    names.collect::<Vec<_>>().join(", ")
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

/// What a person asks for when they bring a text. They can leave out the last two.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookOrder {
    pub story: Slug,
    pub session: u32,
    pub text: String,
    pub audience: Option<Audience>,
    pub pace: Option<u32>,
}

/// A text that is read aloud, and the session it becomes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookText {
    pub story: Slug,
    pub session: u32,
    pub text: String,
    pub audience: Audience,
    /// How many words should go with each picture.
    pub pace: u32,
}

/// How far a text is on its way to a book.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Book {
    /// The text, cut up as [`domain::Manuscript`] does. The first is number 1.
    pub pieces: Vec<String>,
    /// For an audience whose short pages stay whole. Otherwise there are none.
    pub pages: Vec<Page>,
    pub words: usize,
    /// With everyone that earlier sessions mention.
    pub story: Option<Story>,
    /// All of them or none: together they have every word of the text.
    pub scenes: Vec<PlacedScene>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlacedScene {
    pub scene: Scene,
    pub span: Span,
    pub words: usize,
    /// It has far more or far fewer words than the pace asks for, could have another
    /// number of them, and is not one of the author's short pages.
    pub far_off: bool,
}

/// What every picture in a story shares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Look {
    /// Without one, the saved title stays. A new story needs one.
    pub title: Option<String>,
    /// As the title.
    pub style: Option<String>,
    /// Those that are new or change. The others stay as they are.
    pub subjects: Vec<Subject>,
}

/// Turns a text into scenes. Whoever plans them names the words by number and
/// never writes them, so they stay the author's.
pub trait PlanBook: Send + Sync {
    /// Fills in what the person left out. A session that is saved knows whom it is
    /// for, a new one is for the same as the session before it, and each audience
    /// has its usual pace. Saves nothing: the session keeps its audience from the
    /// moment it is planned.
    fn text(&self, order: BookOrder) -> AppResult<BookText>;
    /// Fails if the session holds other words than these, or is planned for another
    /// audience. Then its scenes stay as they are, and so do approved looks.
    fn book(&self, text: &BookText) -> AppResult<Book>;
    /// Returns whose sheet does not fit the new look. Those sheets are not
    /// approved any more. What differs from the saved words only in its spaces
    /// and line breaks is no change.
    ///
    /// Fails and saves nothing if an approved sheet would not fit any more and the
    /// person has not asked for anything in this run.
    fn set_look(&self, run: &RunId, text: &BookText, look: Look) -> AppResult<Vec<Slug>>;
    /// Whether the person has asked for something in this run, which only they can
    /// say, through `person::AllowChanges`. It does not tell what they asked for.
    fn asked(&self, run: &RunId) -> bool;
    /// Puts these scenes in place of the ones that have their words now. Together
    /// with the scenes that stay, they must use every piece once. Pictures stay
    /// with their own scene, as in [`ImportStory::import`].
    fn set_scenes(&self, text: &BookText, scenes: Vec<PlannedScene>) -> AppResult<Book>;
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
    /// These, again if they already have one, in the session's order.
    These(Vec<SceneId>),
}

/// Names one quote. Knowing it gives no right to spend: only a person can accept
/// it, through the crate `person`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuoteId(pub String);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrawPlan {
    pub quote: QuoteId,
    pub scenes: Vec<SceneName>,
    /// For all the scenes together.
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
    /// The quote holds while the app runs, and for exactly this work.
    fn plan(&self, story: &Slug, session: u32, selection: Selection) -> AppResult<DrawPlan>;
    /// Draws one scene of a quote that a person accepted, so the caller can show
    /// progress between scenes. Sends nothing if the quote was not accepted, does
    /// not have the scene, or anything in it changed. Once a request is made, the
    /// yes to that scene is used up, even if the request fails.
    fn draw(&self, quote: &QuoteId, scene: &SceneId) -> AppResult<NewPicture>;
    /// Returns the scene whose picture it is.
    fn choose(
        &self,
        story: &Slug,
        session: u32,
        scene: &SceneRef,
        attempt: u32,
    ) -> AppResult<SceneName>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SheetSelection {
    /// Everyone and everything in the story that has no sheet yet.
    Missing,
    /// These, again if they already have one.
    These(Vec<Slug>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SheetPlan {
    pub quote: QuoteId,
    pub subjects: Vec<Subject>,
    /// For all the sheets together.
    pub cost: Cost,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewSheet {
    /// Not approved yet, whatever the one before it was.
    pub sheet: Sheet,
    pub cost: Cost,
}

/// Draws reference sheets from the fixed descriptions and the style. It has the
/// same lock as [`DrawScenes`]: a quote, a person's yes, and one picture for it.
pub trait DrawSheets: Send + Sync {
    /// Fails if the app was started without a painter, or the painter could not
    /// draw.
    fn ready(&self) -> AppResult<()>;
    /// Adds up the cost. Draws nothing. The quote holds while the app runs, and
    /// for exactly this work.
    fn plan(&self, story: &Slug, selection: SheetSelection) -> AppResult<SheetPlan>;
    /// Draws one sheet of a quote that a person accepted, and makes it the
    /// subject's current one. Earlier files are kept. Otherwise as
    /// [`DrawScenes::draw`].
    fn draw(&self, quote: &QuoteId, subject: &Slug) -> AppResult<NewSheet>;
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

/// Names one run of the agent. Knowing it gives no right to spend.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RunId(pub String);

/// What a person lets the thinking in one run take. One is never taken for the
/// other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThinkingLimit {
    /// Money, in all.
    UpTo(Cost),
    /// The plan that the person already pays for, which has limits of its own.
    OnPlan,
}

/// What a person must allow before a run can think on.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ThinkingAsk {
    #[error("the next answer could pass the limit for thinking: {spent} of {allowed} is spent")]
    Money {
        model: String,
        spent: Cost,
        /// Zero before the first yes.
        allowed: Cost,
        /// A limit for the whole run that leaves room for some more answers.
        suggested: Cost,
    },
    #[error("nobody has allowed thinking on their plan yet")]
    Plan {
        model: String,
        /// Money that was charged even so, which ends an earlier yes to the plan.
        billed: Cost,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThinkingUsed {
    /// An answer that never came counts as the most it can have cost.
    pub spent: Cost,
    /// Answers that were covered by a plan.
    pub plan_answers: u32,
}

/// The language model, held to what a person allowed. Safe for an agent, because
/// the limit is kept here, where it cannot reach.
pub trait Think: Send + Sync {
    /// Starts counting for a new run, which may not think yet. Fails if there is
    /// no language model or it could not answer.
    fn open(&self) -> AppResult<RunId>;
    /// Asks once, for one turn. Sends nothing if the answer could cost more than
    /// what is left, or is not of the kind that was allowed.
    fn think(&self, run: &RunId, request: &ThinkRequest) -> AppResult<Thought>;
    /// Fails just as `think` would if the request is not allowed. Sends nothing.
    fn check(&self, run: &RunId, request: &ThinkRequest) -> AppResult<()>;
    fn used(&self, run: &RunId) -> AppResult<ThinkingUsed>;
}

/// What a book's plan is to a person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookPlan {
    pub title: String,
    pub style: String,
    /// Those who are in this book, with their fixed descriptions.
    pub subjects: Vec<Subject>,
    /// Each becomes one picture.
    pub scenes: Vec<PlacedScene>,
}

/// What one price pays for, each once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Drawings {
    Sheets(Vec<Subject>),
    Pictures(Vec<SceneName>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Price {
    pub quote: QuoteId,
    /// For all of them together.
    pub cost: Cost,
    pub drawings: Drawings,
    /// How many pictures the whole book has.
    pub pictures: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FinishedBook {
    pub print: FinishedBooklet,
    pub screen: FinishedBooklet,
    pub thinking: ThinkingUsed,
}

/// Where a run of the agent is now. All of it comes from the app's own records,
/// except what `Said` and `Question` hold: those are the model's words, which a
/// screen must show as such and never as a price or a fact.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    // These go by. Ask for the next step right away.
    /// The next step asks the language model, which can take a minute or more.
    Thinking,
    /// The plan is new or changed, or was saved before this run.
    Planned(BookPlan),
    Said(String),
    SheetDrawn {
        name: String,
        new: NewSheet,
        done: usize,
        total: usize,
    },
    PictureDrawn {
        new: NewPicture,
        done: usize,
        total: usize,
    },
    // These wait for the person. The same one comes back until they act.
    /// They allow more through `person::AllowThinking`.
    AllowThinking(ThinkingAsk),
    /// They answer through [`MakeBook::say`].
    Question(String),
    /// They say yes through `person::AcceptCost`. A free one needs that too, but
    /// a screen may give it without asking.
    Price(Price),
    /// They approve this very picture through `person::ApproveSheets`.
    LookAtSheet {
        subject: Subject,
        file: PictureName,
    },
    /// Something failed, or was stopped. [`MakeBook::again`] tries again.
    Trouble(String),
    /// They can still ask for changes.
    Finished(FinishedBook),
}

/// The agent: it plans a book from a text with a language model, gets it drawn and
/// makes the booklet. At any step that waits, the person can also ask for a change
/// in their own words, through `say`.
///
/// It can neither accept, allow nor approve anything. It finds out that the person
/// did when the next step works. What is made is in the library at once, so a new
/// run of the same text goes on from there.
pub trait MakeBook: Send + Sync {
    /// Fails if there is no painter or language model, or they are not ready.
    /// Sends nothing.
    fn start(&self, text: BookText) -> AppResult<RunId>;
    /// Does the next piece of work, or says what it waits for: at most one
    /// question to the language model or one picture. Fails only if there is no
    /// such run.
    fn next(&self, run: &RunId) -> AppResult<Step>;
    /// Gives the agent the person's words. It lets go of a price that was shown or
    /// accepted, because the change may touch it, and shows a new one. These words
    /// alone do not let it change approved looks: a screen also calls
    /// `person::AllowChanges`.
    fn say(&self, run: &RunId, words: &str) -> AppResult<()>;
    /// Goes on after `Trouble`.
    fn again(&self, run: &RunId) -> AppResult<()>;
}

/// One file of the public site.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SiteFile {
    /// Relative, with `/` between folders.
    pub path: String,
    pub bytes: Vec<u8>,
}

/// The public site about the app, with its example books. Needs no library.
pub trait MakeSite: Send + Sync {
    fn site(&self) -> AppResult<Vec<SiteFile>>;
}
