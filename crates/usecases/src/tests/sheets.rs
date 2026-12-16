//! Drawing reference sheets, under the same lock as scenes.

use domain::{Cost, SubjectKind};
use fakes::PretendPainter;
use person::{AcceptCost, ApproveSheets};
use ports::driving::{
    AppError, AppResult, DrawSheets, ImportStory, NewSheet, SheetPlan, SheetSelection, ShowSheets,
};

use super::{app, approve, draft, ready, slug};
use crate::UseCases;

const PRICE: u64 = 50_400;

/// The fox has a sheet from the file. The owl and the wood have none.
fn with_others(app: &UseCases) {
    let mut draft = draft();
    let fox = draft.story.subjects[0].clone();
    for (name, kind) in [
        ("owl", SubjectKind::Character),
        ("wood", SubjectKind::Place),
    ] {
        let mut other = fox.clone();
        other.slug = slug(name);
        other.name = name.to_uppercase();
        other.kind = kind;
        other.description = format!("a round {name}");
        draft.story.subjects.push(other);
    }
    app.import(draft).unwrap();
}

fn plan(app: &UseCases, selection: SheetSelection) -> SheetPlan {
    DrawSheets::plan(app, &slug("tale"), selection).unwrap()
}

fn these(names: &[&str]) -> SheetSelection {
    SheetSelection::These(names.iter().map(|n| slug(n)).collect())
}

fn draw(app: &UseCases, plan: &SheetPlan, subject: &str) -> AppResult<NewSheet> {
    DrawSheets::draw(app, &plan.quote, &slug(subject))
}

#[test]
fn missing_sheets_are_drawn_from_descriptions_after_a_yes() {
    let (app, painter) = app(PretendPainter::costing(PRICE));
    with_others(&app);
    let plan = plan(&app, SheetSelection::Missing);
    let names: Vec<_> = plan.subjects.iter().map(|s| s.slug.as_str()).collect();
    assert_eq!(names, ["owl", "wood"]);
    assert_eq!(plan.cost, Cost::micros(2 * PRICE));
    assert_eq!(draw(&app, &plan, "owl").unwrap_err(), AppError::NotAccepted);
    assert!(painter.requests().is_empty());

    app.accept_cost(&plan.quote, plan.cost).unwrap();
    for name in ["owl", "wood"] {
        let new = draw(&app, &plan, name).unwrap();
        assert!(!new.sheet.approved);
        assert_eq!(app.sheet(&slug("tale"), &slug(name)).unwrap(), new.sheet);
        // One yes, one picture.
        assert_eq!(draw(&app, &plan, name).unwrap_err(), AppError::NotQuoted);
    }
    let requests = painter.requests();
    assert_eq!(requests.len(), 2);
    assert!(requests[0].prompt.contains("a round owl"));
    assert!(requests[0].prompt.ends_with("Style: ink\n"));
    assert!(requests[0].sheets.is_empty());
}

#[test]
fn a_redo_is_a_new_file_that_needs_a_new_look() {
    let (app, _) = app(PretendPainter::default());
    ready(&app);
    let (tale, fox) = (slug("tale"), slug("fox"));
    let before = app.sheet(&tale, &fox).unwrap();
    assert!(before.approved);
    let old = app.pictures.load(&before.file).unwrap();

    let plan = plan(&app, these(&["fox", "fox"]));
    assert_eq!(plan.subjects.len(), 1);
    app.accept_cost(&plan.quote, plan.cost).unwrap();
    let new = draw(&app, &plan, "fox").unwrap().sheet;
    assert_ne!(new.file, before.file);
    assert!(!new.approved);
    assert!(app.pictures.load(&before.file).unwrap() == old);
    // A yes to the old picture does not reach the new one.
    let error = app.approve(&tale, &fox, &before.file).unwrap_err();
    assert_eq!(error, AppError::SheetReplaced(fox));
    approve(&app);
}

#[test]
fn a_changed_description_or_style_needs_a_new_quote() {
    let change_and_draw = |change: fn(&mut domain::Story)| {
        let (app, painter) = app(PretendPainter::costing(PRICE));
        ready(&app);
        let plan = plan(&app, these(&["fox"]));
        app.accept_cost(&plan.quote, plan.cost).unwrap();
        let mut edited = draft();
        change(&mut edited.story);
        app.import(edited).unwrap();
        let error = draw(&app, &plan, "fox").unwrap_err();
        assert_eq!(error, AppError::SheetQuoteOutOfDate(slug("fox")));
        assert!(painter.requests().is_empty());
    };
    change_and_draw(|story| story.style = "oil".into());
    change_and_draw(|story| story.subjects[0].description = "a grey fox".into());
}

#[test]
fn a_failed_sheet_uses_up_the_yes_and_changes_nothing() {
    let (app, painter) = app(PretendPainter::failing_after(0));
    ready(&app);
    let plan = plan(&app, these(&["fox"]));
    app.accept_cost(&plan.quote, plan.cost).unwrap();
    assert!(matches!(
        draw(&app, &plan, "fox"),
        Err(AppError::Outside(_))
    ));
    assert_eq!(draw(&app, &plan, "fox").unwrap_err(), AppError::NotQuoted);
    assert_eq!(painter.requests().len(), 1);
    assert!(app.sheet(&slug("tale"), &slug("fox")).unwrap().approved);
}

#[test]
fn a_quote_for_a_sheet_draws_no_scene_and_names_must_exist() {
    let (app, painter) = app(PretendPainter::default());
    ready(&app);
    let plan = plan(&app, these(&["fox"]));
    app.accept_cost(&plan.quote, plan.cost).unwrap();
    let scene = super::id("cue-1");
    let error = ports::driving::DrawScenes::draw(&app, &plan.quote, &scene);
    assert_eq!(error.unwrap_err(), AppError::NotQuoted);
    let nobody = DrawSheets::plan(&app, &slug("tale"), these(&["bat"]));
    assert!(matches!(nobody, Err(AppError::NotFound(_))));
    assert!(painter.requests().is_empty());
}
