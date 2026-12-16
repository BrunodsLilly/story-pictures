//! Runs the agent: the language model takes a turn, its tools do what it asks, and
//! the results go back to it. Between turns the app's own records say what comes
//! next, not the model.
//!
//! `xtask` keeps this crate away from `person` and from whatever leads there. So it
//! can ask for a price but not accept one, and have a sheet drawn but not approve
//! it. Its thinking goes through [`Think`], which holds it to the person's limit.

mod input;
mod run;
#[cfg(test)]
mod tests;
mod tools;
mod words;

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use domain::{DomainError, SceneId, Sheet, Slug, Story, Subject, SubjectKind, plain_text};
use ports::{
    driving::{
        AppError, AppResult, Book, BookPlan, BookText, BookletOrder, DrawScenes, DrawSheets,
        Drawings, Edition, FinishedBook, MakeBook, MakeBooklet, PlacedScene, PlanBook, Price,
        RunId, Selection, SheetSelection, ShowScenes, ShowSheets, Step, Think,
    },
    thinking::{Stop, Turn},
};

use run::{MOST_SPOILED, MOST_TURNS, Quoted, Run};

/// The most letters of the model's, or of a person's, in one message.
const MOST_LETTERS: usize = 4_000;

pub struct Agent {
    pub think: Arc<dyn Think>,
    pub plan: Arc<dyn PlanBook>,
    pub scenes: Arc<dyn ShowScenes>,
    pub sheets: Arc<dyn ShowSheets>,
    pub draw: Arc<dyn DrawScenes>,
    pub draw_sheets: Arc<dyn DrawSheets>,
    pub booklet: Arc<dyn MakeBooklet>,
    pub runs: Runs,
}

/// Runs beyond this many are forgotten, oldest first.
const MOST_RUNS: usize = 100;

/// The runs that were started since the app was, oldest first.
#[derive(Default)]
pub struct Runs(Mutex<Vec<(RunId, Arc<Mutex<Run>>)>>);

fn open<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl MakeBook for Agent {
    fn start(&self, text: BookText) -> AppResult<RunId> {
        self.draw_sheets.ready()?;
        let book = self.plan.book(&text)?;
        let id = self.think.open()?;
        let mut run = Run::new(text);
        if !planned(&book) {
            run.tell(words::begin(&run.text));
        }
        let mut runs = open(&self.runs.0);
        if runs.len() >= MOST_RUNS {
            runs.remove(0);
        }
        runs.push((id.clone(), Arc::new(Mutex::new(run))));
        Ok(id)
    }

    fn next(&self, id: &RunId) -> AppResult<Step> {
        let run = self.run(id)?;
        let mut run = open(&run);
        let step = self.step(id, &mut run).unwrap_or_else(|error| {
            let trouble = error.to_string();
            run.trouble = Some(trouble.clone());
            Step::Trouble(trouble)
        });
        if let Some(place) = run::place(&step) {
            run.at = place;
        }
        Ok(step)
    }

    fn say(&self, id: &RunId, words: &str) -> AppResult<()> {
        let words = plain_text(words, MOST_LETTERS);
        if words.is_empty() {
            return Err(AppError::Rule(DomainError::Empty("what you said".into())));
        }
        let run = self.run(id)?;
        let mut run = open(&run);
        run.refresh();
        run.question = None;
        run.quote = None;
        let message = words::person(&run.at, run.is_new(), &words);
        run.tell(message);
        Ok(())
    }

    fn again(&self, id: &RunId) -> AppResult<()> {
        open(&*self.run(id)?).refresh();
        Ok(())
    }
}

fn planned(book: &Book) -> bool {
    book.story.is_some() && !book.scenes.is_empty()
}

impl Agent {
    fn run(&self, id: &RunId) -> AppResult<Arc<Mutex<Run>>> {
        let runs = open(&self.runs.0);
        let run = runs.iter().find(|(known, _)| known == id);
        run.map(|(_, run)| run.clone())
            .ok_or_else(|| AppError::NotFound("such run any more".into()))
    }

    fn step(&self, id: &RunId, run: &mut Run) -> AppResult<Step> {
        loop {
            if let Some(step) = run.show.pop_front() {
                return Ok(step);
            }
            if let Some(trouble) = &run.trouble {
                return Ok(Step::Trouble(trouble.clone()));
            }
            if let Some(question) = &run.question {
                return Ok(Step::Question(question.clone()));
            }
            if !run.thinking {
                break;
            }
            if !run.told {
                match self.think.check(id, &run.request()) {
                    Err(AppError::ThinkingNotAllowed(ask)) => return Ok(Step::AllowThinking(ask)),
                    other => other?,
                }
                run.told = true;
                return Ok(Step::Thinking);
            }
            run.told = false;
            self.turn(id, run)?;
        }
        self.what_is_left(id, run)
    }

    /// Lets the model answer once, and does what it asks.
    fn turn(&self, id: &RunId, run: &mut Run) -> AppResult<()> {
        if run.turns_left == 0 {
            run.trouble = Some(format!(
                "the model answered {MOST_TURNS} times without finishing"
            ));
            return Ok(());
        }
        run.turns_left -= 1;
        // Never again by itself if this fails: it may have been charged.
        let thought = self.think.think(id, &run.request())?;
        let turn = thought.turn;
        let spoiled = match thought.stop {
            Stop::Refused(why) => {
                let why = plain_text(&why, MOST_LETTERS);
                run.trouble = Some(format!("the model would not answer: {why}"));
                return Ok(());
            }
            Stop::CutOff => Some(words::CUT_OFF.to_owned()),
            Stop::BadCall(why) => Some(words::bad_call(&plain_text(&why, MOST_LETTERS))),
            Stop::Done | Stop::WantsTools
                if turn.calls.is_empty() && turn.text.trim().is_empty() =>
            {
                Some(words::EMPTY.to_owned())
            }
            Stop::Done | Stop::WantsTools => None,
        };
        if let Some(note) = spoiled {
            run.spoiled += 1;
            if run.spoiled >= MOST_SPOILED {
                run.trouble = Some(format!(
                    "the model gave {MOST_SPOILED} answers in a row that could not be used"
                ));
            }
            run.tell(note);
            return Ok(());
        }
        run.spoiled = 0;
        let said = plain_text(&turn.text, MOST_LETTERS);
        if !said.is_empty() {
            run.show.push_back(Step::Said(said));
        }
        let calls = turn.calls.clone();
        run.add(Turn::Model(turn));
        if calls.is_empty() {
            run.thinking = false;
        } else {
            let results = self.use_tools(id, run, &calls);
            run.add(Turn::Results(results));
        }
        Ok(())
    }

    /// What is there says what is still to do.
    fn what_is_left(&self, id: &RunId, run: &mut Run) -> AppResult<Step> {
        let book = self.plan.book(&run.text)?;
        let pictures = book.scenes.len();
        let (Some(story), false) = (book.story, book.scenes.is_empty()) else {
            let question = "The book is not planned yet. What should change?".to_owned();
            run.question = Some(question.clone());
            return Ok(Step::Question(question));
        };
        let cast = cast(&story, &book.scenes);
        let now = (story, book.scenes);
        if run.seen.as_ref() != Some(&now) {
            let plan = BookPlan {
                title: now.0.title.clone(),
                style: now.0.style.clone(),
                subjects: cast.iter().map(|(subject, _)| subject.clone()).collect(),
                scenes: now.1.clone(),
            };
            run.seen = Some(now);
            return Ok(Step::Planned(plan));
        }
        loop {
            if let Some(quoted) = run.quote.take()
                && let Some(step) = self.draw_next(run, quoted, pictures)?
            {
                return Ok(step);
            }
            // There is no quote, or it was no longer good.
            run.quote = self.quote_sheets(run, &cast)?;
            if run.quote.is_some() {
                continue;
            }
            for (subject, _) in &cast {
                if let Some(sheet) = self.sheet(&run.text.story, &subject.slug)?
                    && !sheet.approved
                {
                    return Ok(Step::LookAtSheet {
                        subject: subject.clone(),
                        file: sheet.file,
                    });
                }
            }
            run.quote = self.quote_pictures(run)?;
            if run.quote.is_none() {
                return self.finish(id, run);
            }
        }
    }

    /// For who still needs a sheet, or needs another one.
    fn quote_sheets(&self, run: &Run, cast: &[(Subject, usize)]) -> AppResult<Option<Quoted>> {
        let story = &run.text.story;
        let mut wanted = Vec::new();
        for (subject, scenes) in cast {
            // What is seen only once has nothing to be the same as.
            let needs_one = subject.kind == SubjectKind::Character || *scenes > 1;
            if run.redo_sheets.contains(&subject.slug)
                || (needs_one && self.sheet(story, &subject.slug)?.is_none())
            {
                wanted.push(subject.slug.clone());
            }
        }
        if wanted.is_empty() {
            return Ok(None);
        }
        let plan = self
            .draw_sheets
            .plan(story, SheetSelection::These(wanted))?;
        Ok(Some(Quoted {
            id: plan.quote,
            cost: plan.cost,
            drawings: Drawings::Sheets(plan.subjects),
            done: 0,
        }))
    }

    fn quote_pictures(&self, run: &Run) -> AppResult<Option<Quoted>> {
        let text = &run.text;
        let state = self.scenes.scenes(&text.story, text.session)?;
        let mut wanted = Vec::new();
        for item in state.scenes {
            let id = item.scene.id;
            if run.redo_pictures.contains(&id) || item.attempts.iter().all(|a| !a.chosen) {
                wanted.push(id);
            }
        }
        if wanted.is_empty() {
            return Ok(None);
        }
        let wanted = Selection::These(wanted);
        let plan = self.draw.plan(&text.story, text.session, wanted)?;
        Ok(Some(Quoted {
            id: plan.quote,
            cost: plan.cost,
            drawings: Drawings::Pictures(plan.scenes),
            done: 0,
        }))
    }

    /// Draws one more, if a person accepted the quote: only trying tells. Gives
    /// nothing if the quote is no longer good. After a failure there is no quote
    /// either, so that going on needs a new yes.
    fn draw_next(
        &self,
        run: &mut Run,
        mut quoted: Quoted,
        pictures: usize,
    ) -> AppResult<Option<Step>> {
        let done = quoted.done + 1;
        let (drawn, total) = match &quoted.drawings {
            Drawings::Sheets(subjects) => {
                let subject = &subjects[quoted.done];
                let drawn = self.draw_sheets.draw(&quoted.id, &subject.slug).map(|new| {
                    run.redo_sheets.retain(|slug| *slug != subject.slug);
                    Step::SheetDrawn {
                        name: subject.name.clone(),
                        new,
                        done,
                        total: subjects.len(),
                    }
                });
                (drawn, subjects.len())
            }
            Drawings::Pictures(scenes) => {
                let scene = &scenes[quoted.done];
                let drawn = self.draw.draw(&quoted.id, &scene.id).map(|new| {
                    run.redo_pictures.retain(|id| *id != scene.id);
                    Step::PictureDrawn {
                        new,
                        done,
                        total: scenes.len(),
                    }
                });
                (drawn, scenes.len())
            }
        };
        match drawn {
            Ok(step) => {
                quoted.done = done;
                run.quote = (done < total).then_some(quoted);
                Ok(Some(step))
            }
            Err(AppError::NotAccepted) => {
                let price = Price {
                    quote: quoted.id.clone(),
                    cost: quoted.cost,
                    drawings: quoted.drawings.clone(),
                    pictures,
                };
                run.quote = Some(quoted);
                Ok(Some(Step::Price(price)))
            }
            Err(
                AppError::NotQuoted
                | AppError::QuoteOutOfDate(_)
                | AppError::SheetQuoteOutOfDate(_),
            ) => Ok(None),
            Err(other) => Err(other),
        }
    }

    fn finish(&self, id: &RunId, run: &Run) -> AppResult<Step> {
        let make = |edition| {
            let order = BookletOrder {
                edition,
                words: true,
            };
            self.booklet.make(&run.text.story, run.text.session, order)
        };
        Ok(Step::Finished(FinishedBook {
            print: make(Edition::Print)?,
            screen: make(Edition::Screen)?,
            thinking: self.think.used(id)?,
        }))
    }

    fn sheet(&self, story: &Slug, subject: &Slug) -> AppResult<Option<Sheet>> {
        match self.sheets.sheet(story, subject) {
            Err(AppError::NotFound(_)) => Ok(None),
            other => other.map(Some),
        }
    }

    fn pictured(&self, text: &BookText) -> AppResult<Vec<SceneId>> {
        let state = self.scenes.scenes(&text.story, text.session)?;
        let pictured = state.scenes.into_iter().filter(|s| !s.attempts.is_empty());
        Ok(pictured.map(|s| s.scene.id).collect())
    }
}

/// Who is in the scenes, and in how many, in the story's order.
fn cast(story: &Story, scenes: &[PlacedScene]) -> Vec<(Subject, usize)> {
    let subjects = story.subjects.iter().map(|subject| {
        let with = scenes
            .iter()
            .filter(|s| s.scene.subjects.contains(&subject.slug));
        (subject.clone(), with.count())
    });
    subjects.filter(|(_, scenes)| *scenes > 0).collect()
}
