use domain::{Image, SizeLimit, Slug};
use ports::{
    driven::{Booklet, BookletPage},
    driving::{AppError, AppResult, BookletOrder, Edition, FinishedBooklet, MakeBooklet},
};

use crate::UseCases;

/// Over 230 dots per inch across the 10.2 inches a picture can have on paper.
const ON_PAPER: SizeLimit = SizeLimit {
    long_side: 2_400,
    bytes: 1_500_000,
};
/// Sharp across a phone or a laptop window, and 26 of them stay under 15 MB
/// once they are written as text, which takes a third more.
const ON_SCREEN: SizeLimit = SizeLimit {
    long_side: 1_600,
    bytes: 400_000,
};

impl MakeBooklet for UseCases {
    fn make(&self, story: &Slug, session: u32, order: BookletOrder) -> AppResult<FinishedBooklet> {
        let loaded = self.load(story, session)?;
        let mut missing = Vec::new();
        let mut chosen = Vec::new();
        for scene in &loaded.session.scenes {
            match loaded.chosen(scene) {
                Some(attempt) => chosen.push((scene, attempt)),
                None => missing.push(scene.name()),
            }
        }
        if !missing.is_empty() {
            return Err(AppError::NotDrawn(missing));
        }
        let limit = match order.edition {
            Edition::Print => ON_PAPER,
            Edition::Screen => ON_SCREEN,
        };
        let audience = loaded.session.audience;
        let words = if audience.pace().by_line {
            domain::words_by_line
        } else {
            domain::words
        };
        let mut pages = Vec::new();
        for (scene, attempt) in chosen {
            let text = scene.text.as_deref().filter(|_| order.words);
            pages.push(BookletPage {
                number: scene.number,
                cue: scene.cue.clone(),
                page: scene.page,
                words: text.map(words).unwrap_or_default(),
                picture: self.for_booklet(self.pictures.load(&attempt.file)?, limit),
            });
        }
        let outdated = loaded.outdated();
        let booklet = Booklet {
            title: loaded.story.title,
            session,
            audience,
            pages,
        };
        let document = match order.edition {
            Edition::Print => self.renderer.print(&booklet)?,
            Edition::Screen => self.renderer.screen(&booklet)?,
        };
        Ok(FinishedBooklet {
            document,
            pages: booklet.pages.len(),
            outdated,
        })
    }
}

impl UseCases {
    /// A picture that cannot be shrunk goes in as it is: a browser may still
    /// show it, and only the size of the booklet is at stake.
    fn for_booklet(&self, image: Image, limit: SizeLimit) -> Image {
        match self.shrinker.shrink(&image, limit) {
            Ok(Some(smaller)) => smaller,
            Ok(None) | Err(_) => image,
        }
    }
}
