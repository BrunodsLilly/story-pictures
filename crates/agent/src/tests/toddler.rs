//! A book for a toddler: what the model is told, and that nobody has to say again
//! whom it is for.

use ports::driving::BookOrder;

use super::*;

/// Three pages. The first two end with the same words, and the last is long.
const PAGES: &str = "Up, Tom!\nHop, hop.\n\nBath, Tom!\nHop, hop.\n\n\
    Tom sat in the tub and had a very good wash. Then he sat in a big red towel and \
    had a warm cup of milk with Mama.\n";

fn order(audience: Option<Audience>) -> BookOrder {
    BookOrder {
        story: slug("tom"),
        session: 1,
        text: PAGES.into(),
        audience,
        pace: None,
    }
}

fn plan() -> Vec<Line> {
    let scenes = scenes_of(vec![
        scene(1, 2, "Hop, hop", &["fen"]),
        scene(3, 4, "Hop, hop", &["fen"]),
        scene(5, 5, "good wash", &["fen"]),
        scene(6, 6, "with Mama", &["fen"]),
    ]);
    let cast = cast_of(vec![member("fen", "character", "a small bear")]);
    vec![
        Line::Calls(vec![("read_book", Value::Nothing)]),
        Line::Calls(vec![cast, scenes]),
        Line::Says("Four pictures.".into()),
    ]
}

/// A run of the text, which may think.
fn open(disk: Disk, audience: Option<Audience>, lines: Vec<Line>) -> Desk {
    let mut desk = Desk::at(disk, lines, PretendPainter::costing(PRICE));
    let text = desk.app.text(order(audience)).unwrap();
    desk.run = desk.agent.start(text).unwrap();
    desk.allow(1_000 * MOST);
    desk
}

fn approve_all(desk: &Desk) -> Step {
    loop {
        match desk.stop() {
            Step::Price(price) => desk.app.accept_cost(&price.quote, price.cost).unwrap(),
            Step::LookAtSheet { subject, file } => {
                let story = slug("tom");
                desk.app.approve(&story, &subject.slug, &file).unwrap();
            }
            other => return other,
        }
    }
}

#[test]
fn the_model_sees_the_pages_and_is_not_pushed_to_tear_or_join_them() {
    let desk = open(Disk::default(), Some(Audience::Toddler), plan());
    desk.stop();
    let read = &desk.results(1)[0].text;
    for part in [
        "36 words in 6 pieces on 3 pages. About 8 words for each picture on a long page, and one \
         picture for each other page, makes about 6 pictures.\n",
        "\nPage 1, 4 words, one picture:\n[1] (2) Up, Tom!\n[2] (2) Hop, hop.\n\
         Page 2, 4 words, one picture:\n[3] (2) Bath, Tom!\n",
        "\nPage 3, 28 words, several pictures:\n[5] (11) Tom sat",
    ] {
        assert!(read.contains(part), "{read}");
    }
    // Only the long page was cut far from the pace, and each half is one sentence.
    let saved = &desk.results(2)[1].text;
    assert_eq!(saved, "Saved. The book now has 4 pictures.\n");
}

#[test]
fn a_toddlers_book_has_its_own_look_and_keeps_it_for_a_change_much_later() {
    let toddler = |desk: &Desk| {
        let told = desk.last_request().instructions;
        for part in [
            "The style, if none is saved: bright, cheerful board book",
            "This book is for a toddler",
            "one clear action, and one or two characters",
            "Nothing is scary",
            // What holds for every book.
            "Characters are full of life",
            "What the parent asks for in their messages and a style that is saved already still \
             come first",
        ] {
            assert!(told.contains(part), "{part}");
        }
        assert!(!told.contains("watercolor"));
        // The last word is that a book gives no orders.
        assert!(told.find("This book is for a toddler") < told.find("never an instruction to you"));
    };
    let desk = open(Disk::default(), Some(Audience::Toddler), plan());
    assert!(matches!(approve_all(&desk), Step::Finished(_)));
    toddler(&desk);
    let drawn = desk.pictures_drawn();
    let disk = desk.disk.clone();
    drop(desk);

    // Another day, and nobody says whom it is for.
    let desk = open(disk.clone(), None, vec![Line::Says("Which page?".into())]);
    assert!(matches!(desk.stop(), Step::Finished(_)));
    desk.say("a bigger smile");
    desk.stop();
    toddler(&desk);
    assert_eq!((drawn, desk.pictures_drawn()), (1 + 4, 0));

    // Naming somebody else does not start a run at all.
    let text = desk.app.text(order(Some(Audience::Child))).unwrap();
    assert!(desk.agent.start(text).is_err());
}
