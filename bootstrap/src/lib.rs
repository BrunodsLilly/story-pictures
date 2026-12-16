//! The only crate that knows the driven adapters. It plugs them into the use
//! cases and hands the driving ports to an app.

use std::{path::PathBuf, sync::Arc};

use fakes::PretendPainter;
use files::PictureFolder;
use html::HtmlRenderer;
use ports::{
    driven::{Painter, PortError, PortResult},
    driving::{DrawScenes, ImportStory, MakeBooklet, PrepareSheets},
};
use sqlite::SqliteLibrary;
use usecases::UseCases;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PainterChoice {
    /// Placeholder pictures. Free, and needs no key.
    Pretend,
}

#[derive(Debug, Clone)]
pub struct Config {
    /// The folder that holds everything.
    pub home: PathBuf,
    pub painter: PainterChoice,
}

pub struct App {
    pub import: Arc<dyn ImportStory>,
    pub sheets: Arc<dyn PrepareSheets>,
    pub scenes: Arc<dyn DrawScenes>,
    pub booklet: Arc<dyn MakeBooklet>,
    /// Where pictures are kept, for showing a path to the user.
    pub pictures: PathBuf,
}

pub fn start(config: Config) -> PortResult<App> {
    // Pretend pictures get their own library, so they never count as drawn in the real one.
    let (home, painter): (PathBuf, Arc<dyn Painter>) = match config.painter {
        PainterChoice::Pretend => (
            config.home.join("pretend"),
            Arc::new(PretendPainter::default()),
        ),
    };
    std::fs::create_dir_all(&home).map_err(|e| PortError::new("creating the library", e))?;
    let pictures = home.join("pictures");
    let app = Arc::new(UseCases {
        library: Arc::new(SqliteLibrary::open(&home.join("library.db"))?),
        pictures: Arc::new(PictureFolder::new(pictures.clone())),
        painter,
        renderer: Arc::new(HtmlRenderer),
    });
    Ok(App {
        import: app.clone(),
        sheets: app.clone(),
        scenes: app.clone(),
        booklet: app,
        pictures,
    })
}
