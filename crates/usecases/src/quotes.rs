use std::{
    hash::{BuildHasher, RandomState},
    sync::{Mutex, MutexGuard, PoisonError},
};

use domain::{Cost, PictureName, SceneId, Slug};
use ports::driving::{AppError, AppResult, QuoteId};

/// Quotes nobody has accepted are forgotten beyond this many, oldest first.
const MOST_WAITING: usize = 100;

/// What one picture is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Work {
    Scene { session: u32, id: SceneId },
    Sheet(Slug),
}

/// Everything that is fixed by a yes to one picture. Drawing sends this and
/// nothing else, and only while the story still asks for exactly this.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Job {
    pub story: Slug,
    pub work: Work,
    pub model: String,
    pub prompt: String,
    /// With their subjects, in the order the prompt numbers them. A saved
    /// picture never changes, so its name stands for it.
    pub sheets: Vec<(Slug, PictureName)>,
    pub cost: Cost,
}

struct Quote {
    id: QuoteId,
    cost: Cost,
    accepted: bool,
    /// Those not drawn yet.
    jobs: Vec<Job>,
}

/// The costs that were quoted, and which of them a person accepted. Kept only
/// while the app runs: when in doubt, the person is asked again. So an app must
/// hold on to its use cases between the quote and the drawing.
#[derive(Default)]
pub struct Quotes(Mutex<Vec<Quote>>);

impl Quotes {
    fn all(&self) -> MutexGuard<'_, Vec<Quote>> {
        // No change below can stop halfway, so the list is still good.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn add(&self, jobs: Vec<Job>) -> QuoteId {
        // Random, so that a late yes to a quote from before a restart cannot
        // land on another one.
        let id = QuoteId(format!("{:016x}", RandomState::new().hash_one(())));
        let mut quotes = self.all();
        if quotes.iter().filter(|q| !q.accepted).count() >= MOST_WAITING
            && let Some(oldest) = quotes.iter().position(|q| !q.accepted)
        {
            quotes.remove(oldest);
        }
        quotes.push(Quote {
            id: id.clone(),
            cost: jobs.iter().map(|j| j.cost).sum(),
            accepted: false,
            jobs,
        });
        id
    }

    /// Saying yes twice is the same as once: what was drawn stays used up.
    pub(crate) fn accept(&self, id: &QuoteId, cost: Cost) -> AppResult<()> {
        let mut quotes = self.all();
        let quote = quotes.iter_mut().find(|q| q.id == *id);
        let quote = quote.ok_or(AppError::NotQuoted)?;
        if quote.cost != cost {
            return Err(AppError::OtherCost {
                quoted: quote.cost,
                accepted: cost,
            });
        }
        quote.accepted = true;
        Ok(())
    }

    /// What was accepted for this picture and not drawn yet.
    pub(crate) fn accepted(&self, id: &QuoteId, wanted: impl Fn(&Work) -> bool) -> AppResult<Job> {
        let quotes = self.all();
        let quote = quotes.iter().find(|q| q.id == *id);
        let quote = quote.ok_or(AppError::NotQuoted)?;
        let job = quote.jobs.iter().find(|j| wanted(&j.work));
        let job = job.ok_or(AppError::NotQuoted)?;
        if !quote.accepted {
            return Err(AppError::NotAccepted);
        }
        Ok(job.clone())
    }

    /// Takes the picture out of the quote. Of two calls at once, one fails.
    pub(crate) fn use_up(&self, id: &QuoteId, work: &Work) -> AppResult<()> {
        let mut quotes = self.all();
        let quote = quotes.iter_mut().find(|q| q.id == *id && q.accepted);
        let jobs = &mut quote.ok_or(AppError::NotQuoted)?.jobs;
        let job = jobs.iter().position(|j| j.work == *work);
        jobs.remove(job.ok_or(AppError::NotQuoted)?);
        quotes.retain(|q| !q.accepted || !q.jobs.is_empty());
        Ok(())
    }
}
