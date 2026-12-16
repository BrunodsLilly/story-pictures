use domain::{PictureName, Sheet, Slug};
use person::ApproveSheets;
use ports::driving::{AppError, AppResult, ShowSheets};

use crate::UseCases;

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
