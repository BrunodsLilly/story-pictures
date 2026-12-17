//! The pretend model is for trying the app for free, so it must be able to plan
//! any text that a real one would be given.

use fakes::PretendThinker;

use super::*;

/// Makes the whole book and then asks for one change.
fn make(text: &str, audience: Audience, pace: u32) -> (usize, String) {
    let app = Arc::new(UseCases {
        library: Arc::new(MemoryLibrary::default()),
        pictures: Arc::new(MemoryPictures::default()),
        shrinker: Arc::new(CuttingShrinker),
        painter: Some(Arc::new(PretendPainter::default())),
        thinker: Some(Arc::new(PretendThinker)),
        renderer: Arc::new(PlainRenderer),
        keys: Arc::new(MemoryKeys::default()),
        quotes: Quotes::default(),
        budgets: Budgets::default(),
    });
    let agent = agent(&app);
    let text = BookText {
        text: text.into(),
        audience,
        pace,
        ..super::text()
    };
    let run = agent.start(text.clone()).unwrap();
    let mut asked = false;
    for _ in 0..1_000 {
        match agent.next(&run).unwrap() {
            Step::AllowThinking(_) => {
                app.allow(&run, ThinkingLimit::UpTo(Cost::ZERO)).unwrap();
            }
            Step::Price(price) => app.accept_cost(&price.quote, price.cost).unwrap(),
            Step::LookAtSheet { subject, file } => {
                app.approve(&text.story, &subject.slug, &file).unwrap();
            }
            Step::Finished(book) if asked => {
                let saved = app.book(&text).unwrap();
                let words = saved.scenes.iter().map(|s| s.scene.text.clone().unwrap());
                assert_eq!(words.collect::<String>(), text.text);
                let looks = saved.story.unwrap().subjects.remove(0).description;
                return (book.print.pages, looks);
            }
            Step::Finished(_) => {
                agent.say(&run, "add a hat").unwrap();
                app.allow_changes(&run).unwrap();
                asked = true;
            }
            Step::Question(why) | Step::Trouble(why) => panic!("{why}"),
            _ => {}
        }
    }
    panic!("it never ends");
}

#[test]
fn the_pretend_model_makes_a_book_of_any_text() {
    let long = format!("{TEXT}\n").repeat(20);
    for (text, pace, pictures) in [
        (TEXT, 13, 4),
        (TEXT, 40, 2),
        (&long, 40, 23),
        ("Hi.", 40, 1),
        (
            "> Hop *on*,\n> hop off.\n\n* * *\n\n\"Un*believ*able!\" (1) he said.",
            10,
            1,
        ),
    ] {
        let (pages, looks) = make(text, Audience::Child, pace);
        assert_eq!(pages, pictures, "{text}");
        assert!(looks.ends_with("; add a hat"), "{looks}");
    }
}

#[test]
fn the_pretend_model_keeps_a_toddlers_short_pages_whole() {
    let refrain = "Up, Tom!\nHop, hop.\n\nUp, Tom!\nHop, hop.\n\n* * *\n\nDown, Tom.\n\n";
    let lines = "red ball\nblue ball\n".repeat(6);
    let long = "Tom sat in the tub and had a very good wash. ".repeat(3);
    for (text, pace, pictures) in [
        (refrain, 8, 3),
        (refrain, 3, 3),
        // With no blank line, each line is a page.
        (&lines, 8, 12),
        (&format!("{refrain}{long}"), 8, 3 + 3),
        ("Hi.", 8, 1),
    ] {
        let (pages, _) = make(text, Audience::Toddler, pace);
        assert_eq!(pages, pictures, "{text}");
    }
}
