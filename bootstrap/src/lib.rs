//! The only crate that knows the driven adapters. It plugs them into the use
//! cases and hands the driving ports to an app.

use std::{path::PathBuf, sync::Arc};

use domain::Provider;
use fakes::PretendPainter;
use files::PictureFolder;
use gemini::GeminiPainter;
use html::HtmlRenderer;
use person::{AcceptCost, ApproveSheets, KeepKey};
use ports::{
    driven::{KeyStore, Painter, PortError, PortResult},
    driving::{
        DrawByHand, DrawScenes, DrawSheets, ImportStory, MakeBooklet, ShowScenes, ShowSheets,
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

/// Who can be paid, and so needs a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Paid {
    Gemini,
}

impl Paid {
    pub fn provider(self) -> Provider {
        match self {
            Self::Gemini => gemini::provider(),
        }
    }
}

pub struct Config {
    /// The folder that holds everything.
    pub home: PathBuf,
    /// Without one, the real library opens but nothing can be drawn.
    pub painter: Option<PainterChoice>,
    /// Where API keys are kept: [`keychain`] on a Mac.
    pub keys: Arc<dyn KeyStore>,
    /// Draw through this address instead of Google's, for tests.
    pub gemini_url: Option<String>,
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
    pub person: Person,
    /// Where pictures are kept, for showing a path to the user.
    pub pictures: PathBuf,
}

/// What only a person may do. Never give these to an agent.
pub struct Person {
    pub cost: Arc<dyn AcceptCost>,
    pub sheets: Arc<dyn ApproveSheets>,
    pub key: Arc<dyn KeepKey>,
}

/// The Mac's login Keychain.
#[cfg(target_os = "macos")]
pub fn keychain() -> Arc<dyn KeyStore> {
    Arc::new(keychain::Keychain)
}

pub fn start(config: Config) -> PortResult<App> {
    // Pretend pictures get their own library, so they never count as drawn in the real one.
    let (home, painter): (PathBuf, Option<Arc<dyn Painter>>) = match config.painter {
        None => (config.home, None),
        Some(PainterChoice::Pretend) => (
            config.home.join("pretend"),
            Some(Arc::new(PretendPainter::default())),
        ),
        Some(PainterChoice::Gemini) => {
            let painter = GeminiPainter::new(config.keys.clone());
            let painter = match &config.gemini_url {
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
        thinker: None,
        quotes: Quotes::default(),
        budgets: Budgets::default(),
    });
    Ok(App {
        import: app.clone(),
        scenes: app.clone(),
        sheets: app.clone(),
        draw: app.clone(),
        draw_sheets: app.clone(),
        by_hand: app.clone(),
        booklet: app.clone(),
        person: Person {
            cost: app.clone(),
            sheets: app.clone(),
            key: app,
        },
        pictures,
    })
}
