use std::collections::HashSet;

use domain::{Image, PictureName, Sheet, Slug, Story, Subject};
use person::ApproveSheets;
use ports::{
    driven::{PaintRequest, Painter},
    driving::{
        AppError, AppResult, DrawSheets, NewSheet, QuoteId, SheetPlan, SheetSelection, ShowSheets,
    },
};

use crate::{
    UseCases,
    quotes::{Job, Work},
};

impl ShowSheets for UseCases {
    fn sheet(&self, story: &Slug, subject: &Slug) -> AppResult<Sheet> {
        let mut sheets = self.library.sheets(story)?.into_iter();
        sheets
            .find(|s| &s.subject == subject)
            .ok_or_else(|| AppError::NotFound(format!("sheet for {subject} in {story}")))
    }
}

impl ApproveSheets for UseCases {
    fn approve(&self, story: &Slug, subject: &Slug, seen: &PictureName) -> AppResult<()> {
        if self.library.approve_sheet(story, subject, seen)? {
            return Ok(());
        }
        // Either there is no sheet at all, or it is another picture by now.
        self.sheet(story, subject)?;
        Err(AppError::SheetReplaced(subject.clone()))
    }
}

/// What drawing the sheet would send now, and its price.
fn job(story: &Story, subject: &Subject, painter: &dyn Painter) -> Job {
    Job {
        story: story.slug.clone(),
        work: Work::Sheet(subject.slug.clone()),
        model: painter.model().to_owned(),
        prompt: prompts::sheet_prompt(story, subject),
        sheets: Vec::new(),
        cost: painter.estimate(0),
    }
}

impl DrawSheets for UseCases {
    fn ready(&self) -> AppResult<()> {
        Ok(self.painter()?.ready()?)
    }

    fn plan(&self, story: &Slug, selection: SheetSelection) -> AppResult<SheetPlan> {
        let painter = self.painter()?;
        let story = self.story(story)?;
        let subjects: Vec<Subject> = match selection {
            SheetSelection::Missing => {
                let sheets = self.library.sheets(&story.slug)?;
                let mut subjects = story.subjects.clone();
                subjects.retain(|s| sheets.iter().all(|sheet| sheet.subject != s.slug));
                subjects
            }
            SheetSelection::These(wanted) => {
                let mut seen = HashSet::new();
                let once = wanted.iter().filter(|slug| seen.insert(*slug));
                let found = once.map(|slug| subject(&story, slug).cloned());
                found.collect::<AppResult<_>>()?
            }
        };
        if !subjects.is_empty() {
            painter.ready()?;
        }
        let jobs: Vec<Job> = subjects.iter().map(|s| job(&story, s, painter)).collect();
        Ok(SheetPlan {
            subjects,
            cost: jobs.iter().map(|j| j.cost).sum(),
            quote: self.quotes.add(jobs),
        })
    }

    fn draw(&self, quote: &QuoteId, wanted: &Slug) -> AppResult<NewSheet> {
        let painter = self.painter()?;
        let work = Work::Sheet(wanted.clone());
        let accepted = self.quotes.accepted(quote, |w| *w == work)?;
        let story = self.story(&accepted.story)?;
        if job(&story, subject(&story, wanted)?, painter) != accepted {
            return Err(AppError::SheetQuoteOutOfDate(wanted.clone()));
        }
        // Before sending, because a request that fails may still be charged.
        self.quotes.use_up(quote, &work)?;
        let painting = painter.paint(&PaintRequest {
            prompt: accepted.prompt,
            sheets: Vec::new(),
        })?;
        let sheet = self.add_sheet(&story.slug, wanted, &painting.image)?;
        Ok(NewSheet {
            sheet,
            cost: painting.cost,
        })
    }
}

fn subject<'a>(story: &'a Story, wanted: &Slug) -> AppResult<&'a Subject> {
    story
        .subject(wanted)
        .ok_or_else(|| AppError::NotFound(format!("subject called {wanted}")))
}

impl UseCases {
    /// Saves a picture as the subject's current sheet, which nobody has approved.
    pub(crate) fn add_sheet(
        &self,
        story: &Slug,
        subject: &Slug,
        image: &Image,
    ) -> AppResult<Sheet> {
        // The file first: a crash may leave a stray file, never a record without one.
        let hint = format!("{story}/sheets/{subject}");
        let sheet = Sheet {
            subject: subject.clone(),
            file: self.pictures.save(&hint, image)?,
            approved: false,
        };
        self.library.save_sheet(story, &sheet)?;
        Ok(sheet)
    }
}
