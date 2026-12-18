//! The only crate that knows the driven adapters. It plugs them into the use
//! cases and hands the driving ports to an app.

mod choices;

use std::{collections::HashMap, path::PathBuf, sync::Arc};

use agent::{Agent, Runs};
use anthropic::ClaudeThinker;
use fakes::{PretendPainter, PretendThinker};
use files::{ExampleFolder, PictureFolder};
use gemini::{GeminiPainter, GeminiThinker};
use html::HtmlRenderer;
use person::{AcceptCost, AllowChanges, AllowThinking, ApproveSheets, KeepKey};
use ports::{
    driven::{KeyStore, Painter, PortError, PortResult, Thinker},
    driving::{
        DrawByHand, DrawScenes, DrawSheets, ImportStory, MakeBook, MakeBooklet, MakeSite, PlanBook,
        ShowScenes, ShowSheets,
    },
};
use shrink::JpegShrinker;
use sqlite::SqliteLibrary;
use usecases::{Budgets, Quotes, SiteMaker, UseCases};
use xai::{GrokPainter, GrokThinker};

pub use choices::{Choice, Chosen, Paid, PainterChoice, Settings, ThinkerChoice};

pub struct Config {
    /// The folder that holds everything.
    pub home: PathBuf,
    /// Who works now. What is saved in [`Settings`] has no effect by itself.
    pub chosen: Chosen,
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
    /// Says whom a text is for and how it is cut.
    pub plan: Arc<dyn PlanBook>,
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

/// The public site from the words and books in `examples`. Opens no library.
pub fn site(examples: PathBuf) -> Arc<dyn MakeSite> {
    Arc::new(SiteMaker {
        showcase: Arc::new(ExampleFolder::new(examples)),
        renderer: Arc::new(HtmlRenderer),
    })
}

/// Fails if a choice cannot work here, such as a provider that exists only on
/// another kind of device.
pub fn start(config: Config) -> PortResult<App> {
    config.chosen.check()?;
    let keys = || config.keys.clone();
    let url = |paid: Paid| match config.elsewhere.get(&paid) {
        Some(url) => url,
        None => paid.service().base_url,
    };
    let thinker = config.chosen.thinker.map(|choice| -> Arc<dyn Thinker> {
        match choice {
            ThinkerChoice::Pretend => Arc::new(PretendThinker),
            ThinkerChoice::Gemini => Arc::new(GeminiThinker::new(keys()).at(url(Paid::Gemini))),
            ThinkerChoice::Anthropic => {
                Arc::new(ClaudeThinker::new(keys()).at(url(Paid::Anthropic)))
            }
            ThinkerChoice::Xai => Arc::new(GrokThinker::new(keys()).at(url(Paid::Xai))),
        }
    });
    let painter = config.chosen.painter.map(|choice| -> Arc<dyn Painter> {
        match choice {
            PainterChoice::Pretend => Arc::new(PretendPainter::default()),
            PainterChoice::Gemini => Arc::new(GeminiPainter::new(keys()).at(url(Paid::Gemini))),
            PainterChoice::Xai => Arc::new(GrokPainter::new(keys()).at(url(Paid::Xai))),
        }
    });
    // Pretend pictures get their own library, so they never count as drawn in the real one.
    let home = match config.chosen.painter {
        Some(PainterChoice::Pretend) => config.home.join("pretend"),
        _ => config.home,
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
        plan: app.clone(),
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
