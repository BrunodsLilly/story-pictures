use domain::Slug;
use ports::{
    driven::{Booklet, BookletPage},
    driving::{AppError, AppResult, FinishedBooklet, MakeBooklet},
};

use crate::UseCases;

impl MakeBooklet for UseCases {
    fn make(&self, story: &Slug, session: u32) -> AppResult<FinishedBooklet> {
        let loaded = self.load(story, session)?;
        let mut pages = Vec::new();
        let mut missing = Vec::new();
        for scene in &loaded.session.scenes {
            match loaded.chosen(scene.number) {
                Some(attempt) => pages.push(BookletPage {
                    scene: scene.number,
                    cue: scene.cue.clone(),
                    page: scene.page,
                    picture: self.pictures.load(&attempt.file)?,
                }),
                None => missing.push(scene.number),
            }
        }
        if !missing.is_empty() {
            return Err(AppError::NotDrawn(missing));
        }
        let outdated = loaded.outdated();
        let booklet = Booklet {
            title: loaded.story.title,
            session,
            pages,
        };
        Ok(FinishedBooklet {
            document: self.renderer.render(&booklet)?,
            pages: booklet.pages.len(),
            outdated,
        })
    }
}
