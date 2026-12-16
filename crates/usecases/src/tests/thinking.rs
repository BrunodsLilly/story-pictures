//! Tries to think past the limit. Every refusal must come before the language
//! model hears of it.

use std::{sync::Arc, thread};

use domain::Cost;
use fakes::{Line, PretendPainter, ScriptedThinker};
use person::AllowThinking;
use ports::{
    driven::{PortError, ThinkError},
    driving::{AppError, RunId, Think, ThinkingAsk, ThinkingLimit},
    thinking::{Charge, ThinkRequest},
};

use super::app;
use crate::UseCases;

/// What each answer costs, and the most it can.
const COST: u64 = 20_000;
const MOST: u64 = 100_000;

fn thinking(thinker: ScriptedThinker) -> (UseCases, Arc<ScriptedThinker>) {
    let (mut app, _) = app(PretendPainter::default());
    let thinker = Arc::new(thinker);
    app.thinker = Some(thinker.clone());
    (app, thinker)
}

fn says(times: usize) -> ScriptedThinker {
    let thinker = ScriptedThinker::new(vec![Line::Says("hm".into()); times]);
    thinker.costing(Cost::micros(COST), Cost::micros(MOST))
}

fn question() -> ThinkRequest {
    ThinkRequest {
        instructions: String::new(),
        tools: Vec::new(),
        turns: Vec::new(),
        most_output: 100,
    }
}

fn up_to(micros: u64) -> ThinkingLimit {
    ThinkingLimit::UpTo(Cost::micros(micros))
}

fn ask(app: &UseCases, run: &RunId) -> ThinkingAsk {
    let error = app.think(run, &question()).unwrap_err();
    // Asking first gives the same answer.
    assert_eq!(app.check(run, &question()).unwrap_err(), error);
    match error {
        AppError::ThinkingNotAllowed(ask) => ask,
        other => panic!("{other}"),
    }
}

#[test]
fn nothing_is_thought_before_a_person_allows_it() {
    let (app, thinker) = thinking(says(1));
    let run = app.open().unwrap();
    let expected = ThinkingAsk::Money {
        model: "scripted".into(),
        spent: Cost::ZERO,
        allowed: Cost::ZERO,
        // Three times the most, in whole quarters.
        suggested: Cost::micros(500_000),
    };
    assert_eq!(ask(&app, &run), expected);
    // A yes to the plan is no yes to money, and one to another run is none here.
    app.allow(&run, ThinkingLimit::OnPlan).unwrap();
    assert_eq!(ask(&app, &run), expected);
    let other = app.open().unwrap();
    app.allow(&other, up_to(1_000_000)).unwrap();
    app.allow(&run, up_to(MOST - 1)).unwrap();
    ask(&app, &run);
    let made_up = RunId("made-up".into());
    assert!(app.allow(&made_up, up_to(MOST)).is_err());
    assert!(app.think(&made_up, &question()).is_err());
    assert!(thinker.requests().is_empty());
}

#[test]
fn each_answer_is_counted_and_the_limit_holds() {
    let (app, thinker) = thinking(says(9));
    let run = app.open().unwrap();
    app.allow(&run, up_to(MOST + 2 * COST)).unwrap();
    for _ in 0..3 {
        app.think(&run, &question()).unwrap();
    }
    // 60,000 is spent and 60,000 is left, but an answer could cost 100,000.
    assert!(matches!(
        ask(&app, &run),
        ThinkingAsk::Money { spent, allowed, .. }
            if spent == Cost::micros(3 * COST) && allowed == Cost::micros(MOST + 2 * COST)
    ));
    assert_eq!(thinker.requests().len(), 3);
    assert_eq!(app.used(&run).unwrap().spent, Cost::micros(3 * COST));
    app.allow(&run, up_to(MOST + 3 * COST)).unwrap();
    app.think(&run, &question()).unwrap();
    ask(&app, &run);
    assert_eq!(thinker.requests().len(), 4);
}

#[test]
fn an_answer_that_never_came_counts_as_its_most_unless_it_was_surely_free() {
    let lost = || PortError::new("thinking", "lost");
    let script = vec![
        Line::Fails(ThinkError::Free(lost())),
        Line::Fails(ThinkError::MaybeCharged(lost())),
    ];
    let script = ScriptedThinker::new(script).costing(Cost::micros(COST), Cost::micros(MOST));
    let (app, thinker) = thinking(script);
    let run = app.open().unwrap();
    app.allow(&run, up_to(MOST)).unwrap();
    for (requests, spent) in [(1, 0), (2, MOST)] {
        let error = app.think(&run, &question()).unwrap_err();
        assert!(matches!(error, AppError::Outside(_)), "{error}");
        assert_eq!(app.used(&run).unwrap().spent, Cost::micros(spent));
        // It did not try again by itself.
        assert_eq!(thinker.requests().len(), requests);
    }
    ask(&app, &run);
}

#[test]
fn many_calls_at_once_cannot_pass_the_limit_together() {
    let (app, thinker) = thinking(says(8).costing(Cost::micros(MOST), Cost::micros(MOST)));
    let run = app.open().unwrap();
    app.allow(&run, up_to(3 * MOST)).unwrap();
    thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| app.think(&run, &question()).is_ok());
        }
    });
    assert_eq!(thinker.requests().len(), 3);
}

#[test]
fn a_plan_needs_a_yes_of_its_own_and_never_pays_for_a_bill() {
    let (app, thinker) = thinking(ScriptedThinker::new(vec![Line::Says("hm".into())]).on_a_plan());
    let run = app.open().unwrap();
    // Money is no yes to the plan either.
    app.allow(&run, up_to(1_000_000)).unwrap();
    let plan = |billed| ThinkingAsk::Plan {
        model: "scripted".into(),
        billed,
    };
    assert_eq!(ask(&app, &run), plan(Cost::ZERO));
    assert!(thinker.requests().is_empty());
    app.allow(&run, ThinkingLimit::OnPlan).unwrap();
    app.think(&run, &question()).unwrap();
    let used = app.used(&run).unwrap();
    assert_eq!((used.spent, used.plan_answers), (Cost::ZERO, 1));

    // It said the plan would cover it, and then sent a bill.
    let bill = Cost::micros(COST);
    let script = ScriptedThinker::new(vec![Line::Says("hm".into()); 2]);
    let (app, thinker) = thinking(script.on_a_plan().charging(Charge::Money(bill)));
    let run = app.open().unwrap();
    app.allow(&run, ThinkingLimit::OnPlan).unwrap();
    app.think(&run, &question()).unwrap();
    assert_eq!(ask(&app, &run), plan(bill));
    assert_eq!(thinker.requests().len(), 1);
}

#[test]
fn without_a_language_model_there_is_no_run() {
    let (app, _) = app(PretendPainter::default());
    assert_eq!(app.open().unwrap_err(), AppError::NoThinker);
}
