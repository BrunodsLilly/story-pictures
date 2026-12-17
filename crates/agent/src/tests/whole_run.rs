use domain::SceneRef;
use ports::driving::{DrawScenes, Selection, ShowScenes, ShowSheets};

use super::*;

#[test]
fn a_text_becomes_a_booklet_with_a_yes_at_each_stop() {
    let desk = Desk::open(plan());
    let (price, passed) = desk.go_on();
    assert!(matches!(
        &passed[..],
        [Step::Thinking, Step::Thinking, Step::Thinking, Step::Said(_), Step::Planned(plan)]
            if plan.scenes.len() == 3 && plan.subjects.len() == 4
    ));
    // The river is in one scene only, so it needs no sheet.
    assert_eq!(sheets(&price), ["fen", "odile", "boat"]);
    let Step::Price(price) = price else { panic!() };
    assert_eq!(price.cost, Cost::micros(3 * PRICE));
    assert_eq!(price.pictures, 3);
    assert_eq!(desk.pictures_drawn(), 0);
    desk.app.accept_cost(&price.quote, price.cost).unwrap();

    let (mut step, passed) = desk.go_on();
    assert!(matches!(
        &passed[..],
        [
            Step::SheetDrawn {
                done: 1,
                total: 3,
                ..
            },
            Step::SheetDrawn { done: 2, .. },
            Step::SheetDrawn { done: 3, .. },
        ]
    ));
    for name in ["fen", "odile", "boat"] {
        let Step::LookAtSheet { subject, file } = step else {
            panic!("{step:?}")
        };
        assert_eq!(subject.slug, slug(name));
        let now = desk.app.sheet(&slug("fen"), &subject.slug).unwrap();
        assert_eq!(now.file, file);
        desk.app
            .approve(&slug("fen"), &subject.slug, &file)
            .unwrap();
        step = desk.stop();
    }
    assert_eq!(
        pictures(&step),
        ["said-odile-the-owl", "called-fen", "good-night"]
    );
    assert_eq!(desk.pictures_drawn(), 3);
    let Step::Price(price) = step else { panic!() };
    desk.app.accept_cost(&price.quote, price.cost).unwrap();
    let (step, passed) = desk.go_on();
    assert_eq!(passed.len(), 3);
    let Step::Finished(book) = step else {
        panic!("{step:?}")
    };
    assert_eq!(book.print.pages, 3);
    assert!(book.screen.document.contains("called Fen."));
    assert_eq!(book.thinking.spent, Cost::micros(3 * COST));
    assert_eq!(desk.pictures_drawn(), 6);
    desk.check_words();
    // The scene was drawn from the sheets that were approved.
    let last = desk.painter.requests().pop().unwrap();
    assert_eq!(last.sheets.len(), 3);
    assert!(image_text(&last.sheets[0]).contains("fen"));
}

#[test]
fn the_model_reads_the_text_in_numbered_pieces() {
    let desk = Desk::open(plan());
    desk.stop();
    let read = &desk.results(1)[0].text;
    assert!(read.contains("47 words in 9 pieces."), "{read}");
    assert!(read.contains("\n[5] (4) The water was *cold*.\n"), "{read}");
    let saved = &desk.results(2)[1].text;
    assert_eq!(saved, "Saved. The book now has 3 pictures.\n");
}

#[test]
fn every_book_starts_from_the_usual_wishes_and_the_parents_own_come_first() {
    let desk = Desk::open(and(plan(), vec![Line::Says("All right.".into())]));
    desk.stop();
    desk.say("in plain black and white");
    desk.stop();
    let defaults = crate::words::defaults(Audience::Child);
    for request in desk.thinker.requests() {
        assert!(request.instructions.contains(&defaults));
        assert!(!request.instructions.contains("toddler"));
    }
    // Whoever rewrites them must still say that they give way.
    for part in [
        "What the parent asks for in their messages comes first",
        "so does a style that is saved already",
        "The style, if none is saved: playful, colorful watercolor",
    ] {
        assert!(defaults.contains(part), "{part}");
    }
}

#[test]
fn a_change_at_a_sheet_draws_it_again_and_keeps_the_rest() {
    let older = cast_of(vec![member("fen", "character", "an old red fox")]);
    let desk = Desk::open(and(
        plan(),
        vec![
            Line::Calls(vec![older]),
            Line::Says("Fen is old now.".into()),
        ],
    ));
    let Step::Price(price) = desk.stop() else {
        panic!()
    };
    desk.app.accept_cost(&price.quote, price.cost).unwrap();
    let Step::LookAtSheet { file: first, .. } = desk.stop() else {
        panic!()
    };
    desk.say("make the fox older");
    let (price, passed) = desk.go_on();
    assert!(matches!(passed.last(), Some(Step::Planned(_))));
    assert_eq!(sheets(&price), ["fen"]);
    // The model heard what the person was looking at, and their own words last.
    let asked = &desk.thinker.requests()[3].turns;
    let Some(Turn::Person(said)) = asked.last() else {
        panic!("{asked:?}")
    };
    assert!(said.contains("looks at the sheet for fen"), "{said}");
    assert!(said.ends_with("\nmake the fox older"), "{said}");

    assert!(matches!(desk.agree(), Step::Finished(_)));
    let drawn = desk.painter.requests();
    assert_eq!(drawn.len(), 3 + 1 + 3);
    assert!(drawn[3].prompt.contains("an old red fox"));
    let now = desk.app.sheet(&slug("fen"), &slug("fen")).unwrap();
    assert_ne!(now.file, first);
    desk.check_words();
}

#[test]
fn more_pictures_in_the_middle_after_the_book_is_done() {
    let middle = scenes_of(vec![
        scene(4, 5, "was cold", &["fen", "river"]),
        scene(6, 7, "Hop in", &["fen", "odile", "river", "boat"]),
    ]);
    let keep = |(name, input): (&'static str, Value)| {
        let Value::Fields(mut fields) = input else {
            panic!()
        };
        let Value::List(scenes) = &mut fields[0].1 else {
            panic!()
        };
        let Value::Fields(last) = &mut scenes[1] else {
            panic!()
        };
        last.push(("id".into(), t("called-fen")));
        (name, Value::Fields(fields))
    };
    let desk = Desk::open(and(
        plan(),
        vec![
            // It must say which of the two is the old one, and learns that.
            Line::Calls(vec![middle.clone()]),
            Line::Calls(vec![keep(middle)]),
            Line::Says("Two pictures at the river now.".into()),
        ],
    ));
    assert!(matches!(desk.agree(), Step::Finished(_)));
    desk.say("more pictures in the middle");
    // The river is in two scenes now, so it gets a sheet.
    assert_eq!(sheets(&desk.stop()), ["river"]);
    let refused = &desk.results(4)[0];
    assert!(
        refused.failed && refused.text.contains("called-fen"),
        "{refused:?}"
    );
    let Step::Finished(book) = desk.agree() else {
        panic!()
    };
    assert_eq!(book.print.pages, 4);
    assert_eq!(desk.pictures_drawn(), 6 + 1 + 1);
    desk.check_words();
}

#[test]
fn pictures_are_drawn_again_only_if_asked_and_the_wish_can_be_taken_back() {
    let again =
        |ids: &[&str]| Line::Calls(vec![("draw_again", object(&[("pictures", list(ids))]))]);
    let says = || Line::Says("All right.".into());
    let script = vec![
        again(&["good-night", "called-fen"]),
        says(),
        again(&[]),
        says(),
    ];
    let desk = Desk::open(and(plan(), script));
    assert!(matches!(desk.agree(), Step::Finished(_)));
    desk.say("draw the last two again");
    assert_eq!(pictures(&desk.stop()), ["called-fen", "good-night"]);
    desk.say("no, leave them");
    assert!(matches!(desk.stop(), Step::Finished(_)));
    assert_eq!(desk.pictures_drawn(), 6);
}

#[test]
fn a_question_waits_for_its_answer() {
    let ask = ("ask_person", object(&[("question", t("Is Fen a girl?"))]));
    let mut script = plan();
    script.insert(1, Line::Calls(vec![ask]));
    let desk = Desk::open(script);
    assert_eq!(desk.stop(), Step::Question("Is Fen a girl?".into()));
    desk.say("yes");
    assert_eq!(sheets(&desk.stop()).len(), 3);
}

#[test]
fn a_run_that_was_stopped_goes_on_from_what_is_saved() {
    let desk = Desk::open(plan());
    let Step::Price(price) = desk.stop() else {
        panic!()
    };
    desk.app.accept_cost(&price.quote, price.cost).unwrap();
    // One sheet is drawn, and the app is closed.
    assert!(matches!(desk.next(), Step::SheetDrawn { done: 1, .. }));
    let disk = desk.disk.clone();
    drop(desk);

    // Without a word from the model, and with no yes left over.
    let desk = Desk::at(disk, vec![], PretendPainter::costing(PRICE));
    assert!(matches!(desk.next(), Step::Planned(_)));
    assert_eq!(sheets(&desk.stop()), ["odile", "boat"]);
    assert!(matches!(desk.agree(), Step::Finished(_)));
    assert!(desk.thinker.requests().is_empty());
    assert_eq!(desk.pictures_drawn(), 2 + 3);
    desk.check_words();

    let disk = desk.disk.clone();
    drop(desk);
    let says = vec![Line::Says("What should I change?".into())];
    let desk = Desk::at(disk, says, PretendPainter::costing(PRICE));
    desk.allow(MOST);
    assert!(matches!(desk.stop(), Step::Finished(_)));
    assert_eq!(desk.pictures_drawn(), 0);
    // A model that knows nothing yet is told to read first.
    desk.say("make it better");
    desk.stop();
    let Some(Turn::Person(said)) = desk.last_request().turns.pop() else {
        panic!()
    };
    assert!(said.contains("start with read_book"), "{said}");
}

#[test]
fn other_commands_can_work_on_the_same_book_meanwhile() {
    let desk = Desk::open(plan());
    let Step::Price(price) = desk.stop() else {
        panic!()
    };
    desk.app.accept_cost(&price.quote, price.cost).unwrap();
    while let Step::LookAtSheet { subject, file } = desk.stop() {
        desk.app
            .approve(&slug("fen"), &subject.slug, &file)
            .unwrap();
    }
    // Someone draws scene 1 by the plain command.
    let first = Selection::Scene(SceneRef::Number(1));
    let plan = DrawScenes::plan(&*desk.app, &slug("fen"), 1, first).unwrap();
    desk.app.accept_cost(&plan.quote, plan.cost).unwrap();
    DrawScenes::draw(&*desk.app, &plan.quote, &plan.scenes[0].id).unwrap();
    // The price that was shown still holds: it was for all three.
    assert!(matches!(desk.agree(), Step::Finished(_)));
    let state = desk.app.scenes(&slug("fen"), 1).unwrap();
    assert_eq!(state.scenes[0].attempts.len(), 2);
}
