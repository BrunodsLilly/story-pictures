//! Tries to get round the spending lock. Every refusal must come before the
//! painter hears of it.

use std::{sync::Arc, thread};

use domain::{Cost, SceneRef};
use fakes::PretendPainter;
use person::AcceptCost;
use ports::driving::{AppError, Draft, DrawPlan, DrawScenes, ImportStory, QuoteId, Selection};

use super::{accepted, app, approve, draft, id, image, ready, slug};
use crate::{Quotes, UseCases};

const PRICE: u64 = 50_400;

fn priced() -> (UseCases, Arc<PretendPainter>) {
    let (app, painter) = app(PretendPainter::costing(PRICE));
    ready(&app);
    (app, painter)
}

fn quote(app: &UseCases, scene: &str) -> DrawPlan {
    let scene = Selection::Scene(SceneRef::Id(id(scene)));
    app.plan(&slug("tale"), 1, scene).unwrap()
}

/// Says yes, then lets `change` edit the story before scene 1 is drawn.
fn edited_after_the_yes(change: impl FnOnce(&mut Draft)) {
    let (app, painter) = priced();
    let plan = accepted(&app);
    let mut story = draft();
    change(&mut story);
    app.import(story).unwrap();
    // A yes to the new sheet, if there is one, is not a yes to the cost.
    approve(&app);
    let error = app.draw(&plan.quote, &id("cue-1")).unwrap_err();
    assert_eq!(error, AppError::QuoteOutOfDate(id("cue-1")));
    assert!(error.to_string().contains("new quote"), "{error}");
    assert!(painter.requests().is_empty());
}

#[test]
fn nothing_is_drawn_before_a_yes_to_the_exact_price() {
    let (app, painter) = priced();
    let plan = app.plan(&slug("tale"), 1, Selection::Missing).unwrap();
    let draw = || app.draw(&plan.quote, &id("cue-1")).unwrap_err();
    assert_eq!(draw(), AppError::NotAccepted);

    for wrong in [0, PRICE, 3 * PRICE - 1, 3 * PRICE + 1] {
        let error = app.accept_cost(&plan.quote, Cost::micros(wrong));
        assert!(matches!(error, Err(AppError::OtherCost { .. })));
    }
    assert_eq!(draw(), AppError::NotAccepted);
    let made_up = QuoteId("made-up".into());
    assert_eq!(
        app.accept_cost(&made_up, plan.cost),
        Err(AppError::NotQuoted)
    );
    assert_eq!(
        app.draw(&made_up, &id("cue-1")).unwrap_err(),
        AppError::NotQuoted
    );
    assert!(painter.requests().is_empty());

    app.accept_cost(&plan.quote, plan.cost).unwrap();
    app.draw(&plan.quote, &id("cue-1")).unwrap();
    assert_eq!(painter.requests().len(), 1);
}

#[test]
fn free_pictures_go_through_the_same_lock() {
    let (app, painter) = app(PretendPainter::default());
    ready(&app);
    let plan = quote(&app, "cue-1");
    assert_eq!(plan.cost, Cost::ZERO);
    assert_eq!(
        app.draw(&plan.quote, &id("cue-1")).unwrap_err(),
        AppError::NotAccepted
    );
    assert!(painter.requests().is_empty());
}

#[test]
fn a_yes_to_one_quote_is_not_a_yes_to_another() {
    let (app, painter) = priced();
    accepted(&app);
    let other = app.plan(&slug("tale"), 1, Selection::Missing).unwrap();
    assert_eq!(
        app.draw(&other.quote, &id("cue-1")).unwrap_err(),
        AppError::NotAccepted
    );
    assert!(painter.requests().is_empty());
}

#[test]
fn a_yes_pays_for_each_scene_once() {
    let (app, painter) = priced();
    let plan = accepted(&app);
    for scene in &plan.scenes {
        app.draw(&plan.quote, &scene.id).unwrap();
        // Saying the same yes again, as a screen might by mistake, adds nothing.
        let _ = app.accept_cost(&plan.quote, plan.cost);
        assert_eq!(
            app.draw(&plan.quote, &scene.id).unwrap_err(),
            AppError::NotQuoted
        );
    }
    assert_eq!(painter.requests().len(), 3);
    assert_eq!(
        app.accept_cost(&plan.quote, plan.cost),
        Err(AppError::NotQuoted)
    );
}

#[test]
fn many_calls_at_once_draw_a_scene_once() {
    let (app, painter) = priced();
    let plan = accepted(&app);
    let scene = id("cue-2");
    let drawn = thread::scope(|s| {
        let calls: Vec<_> = (0..8)
            .map(|_| s.spawn(|| app.draw(&plan.quote, &scene).is_ok()))
            .collect();
        let results = calls.into_iter().map(|c| c.join().unwrap());
        results.filter(|drawn| *drawn).count()
    });
    assert_eq!((drawn, painter.requests().len()), (1, 1));
}

#[test]
fn a_scene_outside_the_quote_is_not_drawn() {
    let (app, painter) = priced();
    let plan = quote(&app, "cue-1");
    app.accept_cost(&plan.quote, plan.cost).unwrap();
    for scene in ["cue-2", "nowhere"] {
        assert_eq!(
            app.draw(&plan.quote, &id(scene)).unwrap_err(),
            AppError::NotQuoted
        );
    }
    assert!(painter.requests().is_empty());
}

#[test]
fn changed_words_need_a_new_quote() {
    edited_after_the_yes(|d| d.scenes[0].moment = "yawns".into());
    edited_after_the_yes(|d| d.story.style = "oil".into());
    edited_after_the_yes(|d| d.story.subjects[0].description = "a grey fox".into());
}

#[test]
fn a_replaced_sheet_needs_a_new_quote() {
    edited_after_the_yes(|d| d.sheets[0].1 = image("another fox"));
}

#[test]
fn a_replaced_sheet_that_nobody_approved_is_not_sent_either() {
    let (app, painter) = priced();
    let plan = accepted(&app);
    let mut changed = draft();
    changed.sheets[0].1 = image("another fox");
    app.import(changed).unwrap();
    assert_eq!(
        app.draw(&plan.quote, &id("cue-1")).unwrap_err(),
        AppError::QuoteOutOfDate(id("cue-1"))
    );
    assert!(painter.requests().is_empty());
}

#[test]
fn a_scene_that_left_or_got_another_name_needs_a_new_quote() {
    edited_after_the_yes(|d| drop(d.scenes.remove(0)));
    edited_after_the_yes(|d| d.scenes[0].id = Some(id("the-start")));
}

#[test]
fn a_scene_that_only_moved_is_still_the_one_that_was_accepted() {
    let (app, painter) = priced();
    let plan = accepted(&app);
    let mut moved = draft();
    moved.scenes.rotate_left(1);
    moved.scenes[2].text = Some("Once.".into());
    app.import(moved).unwrap();
    let new = app.draw(&plan.quote, &id("cue-1")).unwrap();
    assert_eq!(new.scene.number, 3);
    assert!(painter.requests()[0].prompt.contains("wakes"));
}

#[test]
fn another_painter_or_price_needs_a_new_quote() {
    for changed in [
        PretendPainter::costing(PRICE).called("another"),
        PretendPainter::costing(PRICE + 1),
        PretendPainter::costing(PRICE - 1),
    ] {
        let (mut app, before) = priced();
        let plan = accepted(&app);
        let changed = Arc::new(changed);
        app.painter = Some(changed.clone());
        assert_eq!(
            app.draw(&plan.quote, &id("cue-1")).unwrap_err(),
            AppError::QuoteOutOfDate(id("cue-1"))
        );
        assert!(before.requests().is_empty() && changed.requests().is_empty());
    }
}

#[test]
fn a_failed_request_uses_up_the_yes_to_its_scene_only() {
    let (app, painter) = app(PretendPainter::failing_after(1));
    ready(&app);
    let plan = accepted(&app);
    app.draw(&plan.quote, &id("cue-1")).unwrap();
    let draw = |scene| app.draw(&plan.quote, &id(scene)).unwrap_err();
    assert!(matches!(draw("cue-2"), AppError::Outside(_)));
    assert_eq!(painter.requests().len(), 2);
    app.accept_cost(&plan.quote, plan.cost).unwrap();
    assert_eq!(draw("cue-2"), AppError::NotQuoted);
    assert_eq!(painter.requests().len(), 2);
    assert!(matches!(draw("cue-3"), AppError::Outside(_)));
}

#[test]
fn a_sheet_that_cannot_be_opened_leaves_the_yes_standing() {
    let (app, painter) = app(PretendPainter::default());
    let mut bad = draft();
    bad.sheets[0].1 = image("broken");
    app.import(bad).unwrap();
    approve(&app);
    let plan = accepted(&app);
    for _ in 0..2 {
        assert!(matches!(
            app.draw(&plan.quote, &id("cue-1")),
            Err(AppError::UnusableSheet { .. })
        ));
    }
    assert!(painter.requests().is_empty());
}

#[test]
fn a_yes_does_not_outlive_the_app() {
    let (mut app, painter) = priced();
    let plan = accepted(&app);
    app.quotes = Quotes::default();
    let again = app.plan(&slug("tale"), 1, Selection::Missing).unwrap();
    assert_ne!(again.quote, plan.quote);
    assert_eq!(
        app.accept_cost(&plan.quote, plan.cost),
        Err(AppError::NotQuoted)
    );
    for quote in [&plan.quote, &again.quote] {
        assert!(app.draw(quote, &id("cue-1")).is_err());
    }
    assert!(painter.requests().is_empty());
}

#[test]
fn asking_for_many_quotes_forgets_only_those_nobody_accepted() {
    let (app, painter) = priced();
    let waiting = quote(&app, "cue-1");
    let yes = accepted(&app);
    for _ in 0..100 {
        quote(&app, "cue-1");
    }
    assert_eq!(
        app.accept_cost(&waiting.quote, waiting.cost),
        Err(AppError::NotQuoted)
    );
    app.draw(&yes.quote, &id("cue-1")).unwrap();
    assert_eq!(painter.requests().len(), 1);
}
