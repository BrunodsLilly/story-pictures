use std::{
    hash::{BuildHasher, RandomState},
    sync::{Mutex, MutexGuard, PoisonError},
};

use domain::Cost;
use person::{AllowChanges, AllowThinking};
use ports::{
    driven::{ThinkError, Thinker},
    driving::{AppError, AppResult, RunId, Think, ThinkingAsk, ThinkingLimit, ThinkingUsed},
    thinking::{Charge, ThinkRequest, Thought},
};

use crate::UseCases;

/// Runs beyond this many are forgotten, oldest first. A forgotten run can only
/// stop: it has no limit any more.
const MOST_RUNS: usize = 100;

/// A suggested limit has room for this many more answers at their very worst. An
/// ordinary one costs a small part of that.
const WORST_ANSWERS: u64 = 3;
/// Suggested limits are whole quarters of a dollar.
const STEP: u64 = 250_000;

struct Budget {
    run: RunId,
    /// None until a person says yes.
    limit: Option<ThinkingLimit>,
    /// Counts an answer that is still awaited as the most it can cost.
    spent: Cost,
    plan_answers: u32,
    /// The person has asked for something in it, so approved looks may change.
    changes: bool,
}

/// What a person allowed in each run, and what it has spent on thinking. Kept only
/// while the app runs, like [`crate::Quotes`].
#[derive(Default)]
pub struct Budgets(Mutex<Vec<Budget>>);

impl Budgets {
    fn all(&self) -> MutexGuard<'_, Vec<Budget>> {
        // No change below can stop halfway, so the list is still good.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn with<T>(&self, run: &RunId, change: impl FnOnce(&mut Budget) -> T) -> AppResult<T> {
        let mut budgets = self.all();
        let budget = budgets.iter_mut().find(|b| b.run == *run);
        let budget = budget.ok_or_else(|| AppError::NotFound("such run any more".into()))?;
        Ok(change(budget))
    }

    /// A run that is unknown or forgotten may not.
    pub(crate) fn may_change(&self, run: &RunId) -> bool {
        self.with(run, |b| b.changes).unwrap_or(false)
    }

    fn open(&self) -> RunId {
        let run = RunId(format!("{:016x}", RandomState::new().hash_one(())));
        let mut budgets = self.all();
        if budgets.len() >= MOST_RUNS {
            budgets.remove(0);
        }
        budgets.push(Budget {
            run: run.clone(),
            limit: None,
            spent: Cost::ZERO,
            plan_answers: 0,
            changes: false,
        });
        run
    }
}

impl Budget {
    fn allows(&self, most: Charge, model: &str) -> Result<(), ThinkingAsk> {
        let model = model.to_owned();
        match (most, self.limit) {
            (Charge::Plan, Some(ThinkingLimit::OnPlan)) => Ok(()),
            (Charge::Plan, _) => Err(ThinkingAsk::Plan {
                model,
                billed: self.spent,
            }),
            (Charge::Money(most), limit) => {
                let allowed = match limit {
                    Some(ThinkingLimit::UpTo(allowed)) => Some(allowed),
                    Some(ThinkingLimit::OnPlan) | None => None,
                };
                if allowed.is_some_and(|allowed| self.spent + most <= allowed) {
                    return Ok(());
                }
                Err(ThinkingAsk::Money {
                    model,
                    spent: self.spent,
                    allowed: allowed.unwrap_or_default(),
                    suggested: suggested(self.spent, most),
                })
            }
        }
    }

    /// Sets aside the most an answer can cost, or says what a person must allow
    /// first. Of two calls at once, the second finds the money gone.
    fn set_aside(&mut self, most: Charge, model: &str) -> Result<(), ThinkingAsk> {
        self.allows(most, model)?;
        match most {
            Charge::Money(most) => self.spent = self.spent + most,
            Charge::Plan => self.plan_answers += 1,
        }
        Ok(())
    }

    fn release(&mut self, aside: Charge) {
        if let Charge::Money(most) = aside {
            self.spent = Cost::micros(self.spent.as_micros().saturating_sub(most.as_micros()));
        }
    }

    /// Puts what it really cost in place of what was set aside.
    fn settle(&mut self, aside: Charge, charged: Charge) {
        self.release(aside);
        if let Charge::Money(cost) = charged {
            self.spent = self.spent + cost;
            // It was to be covered by the plan, so the yes was to something else.
            if aside == Charge::Plan {
                self.limit = None;
            }
        }
    }
}

fn suggested(spent: Cost, most: Cost) -> Cost {
    let room = spent.as_micros() + WORST_ANSWERS * most.as_micros();
    Cost::micros(room.div_ceil(STEP) * STEP)
}

impl UseCases {
    fn thinker(&self) -> AppResult<&dyn Thinker> {
        self.thinker.as_deref().ok_or(AppError::NoThinker)
    }
}

impl Think for UseCases {
    fn open(&self) -> AppResult<RunId> {
        self.thinker()?.ready()?;
        Ok(self.budgets.open())
    }

    fn think(&self, run: &RunId, request: &ThinkRequest) -> AppResult<Thought> {
        let thinker = self.thinker()?;
        let most = thinker.most(request);
        self.budgets
            .with(run, |b| b.set_aside(most, thinker.model()))?
            .map_err(AppError::ThinkingNotAllowed)?;
        match thinker.think(request) {
            Ok(thought) => {
                self.budgets.with(run, |b| b.settle(most, thought.charge))?;
                Ok(thought)
            }
            Err(ThinkError::Free(error)) => {
                self.budgets.with(run, |b| b.release(most))?;
                Err(error.into())
            }
            // It stays counted as the most it can have cost.
            Err(ThinkError::MaybeCharged(error)) => Err(error.into()),
        }
    }

    fn check(&self, run: &RunId, request: &ThinkRequest) -> AppResult<()> {
        let thinker = self.thinker()?;
        let most = thinker.most(request);
        let allowed = self
            .budgets
            .with(run, |b| b.allows(most, thinker.model()))?;
        allowed.map_err(AppError::ThinkingNotAllowed)
    }

    fn used(&self, run: &RunId) -> AppResult<ThinkingUsed> {
        self.budgets.with(run, |budget| ThinkingUsed {
            spent: budget.spent,
            plan_answers: budget.plan_answers,
        })
    }
}

impl AllowThinking for UseCases {
    fn allow(&self, run: &RunId, limit: ThinkingLimit) -> AppResult<()> {
        self.budgets.with(run, |b| b.limit = Some(limit))
    }
}

impl AllowChanges for UseCases {
    fn allow_changes(&self, run: &RunId) -> AppResult<()> {
        self.budgets.with(run, |b| b.changes = true)
    }
}
