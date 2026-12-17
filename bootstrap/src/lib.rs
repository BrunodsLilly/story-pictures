//! The only crate that knows the driven adapters. It plugs them into the use
//! cases and hands the driving ports to an app.

use std::{collections::HashMap, path::PathBuf, sync::Arc};

use agent::{Agent, Runs};
use domain::Provider;
use fakes::{PretendPainter, PretendThinker};
use files::PictureFolder;
use gemini::{GeminiPainter, GeminiThinker};
use html::HtmlRenderer;
use person::{AcceptCost, AllowChanges, AllowThinking, ApproveSheets, KeepKey};
use ports::{
    driven::{KeyStore, Painter, PortError, PortResult, Thinker},
    driving::{
        DrawByHand, DrawScenes, DrawSheets, ImportStory, MakeBook, MakeBooklet, ShowScenes,
        ShowSheets,
    },
};
use shrink::JpegShrinker;
use sqlite::SqliteLibrary;
use usecases::{Budgets, Quotes, UseCases};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PainterChoice {
    /// Placeholder pictures. Free, and needs no key.
    Pretend,
    /// Google's Nano Banana 3. Paid, and needs a key.
    Gemini,
}

/// Who reads a text and plans its pictures. Chosen apart from who draws, so the
/// two can come from different providers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThinkerChoice {
    /// Only counts words. Free, and needs no key.
    Pretend,
    /// Google's Gemini 4 Hydrogen. Paid, and needs a key.
    Gemini,
}

/// Who can be paid, and so needs a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Paid {
    Gemini,
}

impl Paid {
    pub fn provider(self) -> Provider {
        match self {
            Self::Gemini => gemini::GOOGLE.provider(),
        }
    }
}

pub struct Config {
    /// The folder that holds everything.
    pub home: PathBuf,
    /// Without one, the real library opens but nothing can be drawn.
    pub painter: Option<PainterChoice>,
    /// Without one, everything works but the agent.
    pub thinker: Option<ThinkerChoice>,
    /// Where API keys are kept: [`keychain`] on a Mac.
    pub keys: Arc<dyn KeyStore>,
    /// Addresses to use instead of the providers' own, for tests.
    pub elsewhere: HashMap<Paid, String>,
}

/// An agent may be handed any of these except `person`.
pub struct App {
    pub import: Arc<dyn ImportStory>,
    pub scenes: Arc<dyn ShowScenes>,
    pub sheets: Arc<dyn ShowSheets>,
    pub draw: Arc<dyn DrawScenes>,
    pub draw_sheets: Arc<dyn DrawSheets>,
    pub by_hand: Arc<dyn DrawByHand>,
    pub booklet: Arc<dyn MakeBooklet>,
    /// Makes a whole book from a text, with the person's yes at each stop.
    pub agent: Arc<dyn MakeBook>,
    pub person: Person,
    /// Where pictures are kept, for showing a path to the user.
    pub pictures: PathBuf,
}

/// What only a person may do. Never give these to an agent.
pub struct Person {
    pub cost: Arc<dyn AcceptCost>,
    pub thinking: Arc<dyn AllowThinking>,
    pub changes: Arc<dyn AllowChanges>,
    pub sheets: Arc<dyn ApproveSheets>,
    pub key: Arc<dyn KeepKey>,
}

/// The Mac's login Keychain.
#[cfg(target_os = "macos")]
pub fn keychain() -> Arc<dyn KeyStore> {
    Arc::new(keychain::Keychain)
}

/// Fails if a choice cannot work here, such as a provider that exists only on
/// another kind of device.
pub fn start(config: Config) -> PortResult<App> {
    let thinker: Option<Arc<dyn Thinker>> = match config.thinker {
        None => None,
        Some(ThinkerChoice::Pretend) => {
            if config.painter.is_some_and(|p| p != PainterChoice::Pretend) {
                let why = "a pretend plan is not worth real pictures: use the pretend painter";
                return Err(PortError::new("starting", why));
            }
            Some(Arc::new(PretendThinker))
        }
        Some(ThinkerChoice::Gemini) => {
            let thinker = GeminiThinker::new(config.keys.clone());
            Some(Arc::new(match config.elsewhere.get(&Paid::Gemini) {
                Some(url) => thinker.at(url),
                None => thinker,
            }))
        }
    };
    // Pretend pictures get their own library, so they never count as drawn in the real one.
    let (home, painter): (PathBuf, Option<Arc<dyn Painter>>) = match config.painter {
        None => (config.home, None),
        Some(PainterChoice::Pretend) => (
            config.home.join("pretend"),
            Some(Arc::new(PretendPainter::default())),
        ),
        Some(PainterChoice::Gemini) => {
            let painter = GeminiPainter::new(config.keys.clone());
            let painter = match config.elsewhere.get(&Paid::Gemini) {
                Some(url) => painter.at(url),
                None => painter,
            };
            (config.home, Some(Arc::new(painter)))
        }
    };
    std::fs::create_dir_all(&home).map_err(|e| PortError::new("creating the library", e))?;
    let pictures = home.join("pictures");
    let app = Arc::new(UseCases {
        library: Arc::new(SqliteLibrary::open(&home.join("library.db"))?),
        pictures: Arc::new(PictureFolder::new(pictures.clone())),
        shrinker: Arc::new(JpegShrinker),
        painter,
        renderer: Arc::new(HtmlRenderer),
        keys: config.keys,
        thinker,
        quotes: Quotes::default(),
        budgets: Budgets::default(),
    });
    let agent = Agent {
        think: app.clone(),
        plan: app.clone(),
        scenes: app.clone(),
        sheets: app.clone(),
        draw: app.clone(),
        draw_sheets: app.clone(),
        booklet: app.clone(),
        runs: Runs::default(),
    };
    Ok(App {
        agent: Arc::new(agent),
        import: app.clone(),
        scenes: app.clone(),
        sheets: app.clone(),
        draw: app.clone(),
        draw_sheets: app.clone(),
        by_hand: app.clone(),
        booklet: app.clone(),
        person: Person {
            cost: app.clone(),
            thinking: app.clone(),
            changes: app.clone(),
            sheets: app.clone(),
            key: app,
        },
        pictures,
    })
}
