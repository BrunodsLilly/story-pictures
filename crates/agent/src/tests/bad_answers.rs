use ports::{
    driven::{PortError, ThinkError},
    thinking::Stop,
};

use super::*;
use crate::run::MOST_TURNS;

fn call(name: &'static str, input: Value) -> Line {
    Line::Calls(vec![(name, input)])
}

fn trouble(step: Step) -> String {
    match step {
        Step::Trouble(why) => why,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_bad_tool_call_goes_back_to_the_model_which_can_fix_it() {
    let gap = vec![
        scene(1, 3, "the owl", &["fen"]),
        scene(5, 9, "good night", &[]),
    ];
    let mut vague = gap.clone();
    vague[1] = object(&[("first", t("four"))]);
    let five = ["a", "b", "c", "d", "e"];
    let crowd = five.iter().map(|id| member(id, "character", "someone"));
    let all = |cue, who: &[&str]| scenes_of(vec![scene(1, 9, cue, who)]);
    let bad = [
        (("draw_now", Value::Nothing), "there is no such tool"),
        (("save_cast", t("fen")), "the input must be an object"),
        (("save_cast", object(&[("title", t("Fen"))])), "is missing"),
        (
            cast_of(vec![member("Fen!", "character", "a fox")]),
            "'Fen!' is not a valid",
        ),
        (
            cast_of(vec![member("fen", "hero", "a fox")]),
            "must be one of",
        ),
        (
            cast_of(vec![member("fen", "character", " ")]),
            "description of fen is empty",
        ),
        (scenes_of(gap), "pieces 4 to 4 are in no scene"),
        (scenes_of(vague), "must be a whole number"),
        (scenes_of(vec![]), "the list of scenes is empty"),
        (
            all("a storm came", &["fen"]),
            "cue of scene 1 is not in the words",
        ),
        (
            all("good night", &["wolf"]),
            "'wolf', which the story does not describe",
        ),
        (all("good night", &five), "the most is 4"),
        (
            ("ask_person", object(&[("question", t("\u{1b}"))])),
            "question is empty",
        ),
        (
            ("draw_again", object(&[("sheets", list(&["fen"]))])),
            "there is no sheet for fen",
        ),
        (
            ("draw_again", object(&[("pictures", list(&["x-1"]))])),
            "no scene called x-1",
        ),
    ];
    for (call, why) in bad {
        let first = vec![cast(), cast_of(crowd.clone().collect())];
        let script = vec![Line::Calls(first), Line::Calls(vec![call])];
        let desk = Desk::open(and(script, plan()));
        assert_eq!(sheets(&desk.stop()).len(), 3);
        let result = &desk.results(2)[0];
        assert!(result.failed && result.text.contains(why), "{result:?}");
        desk.check_words();
    }
}

#[test]
fn an_answer_that_was_cut_off_or_unreadable_is_left_out_and_asked_for_again() {
    for stop in [Stop::CutOff, Stop::BadCall("no braces".into()), Stop::Done] {
        let script = vec![Line::Stops(stop.clone()), Line::Stops(stop.clone())];
        let desk = Desk::open(and(script, plan()));
        assert_eq!(sheets(&desk.stop()).len(), 3);
        let turns = &desk.thinker.requests()[2].turns;
        assert_eq!(turns.len(), 3);
        assert!(turns.iter().all(|turn| matches!(turn, Turn::Person(_))));

        // A third time in a row is enough.
        let desk = Desk::open(vec![Line::Stops(stop); 9]);
        assert!(trouble(desk.stop()).contains("3 answers in a row"));
        assert_eq!(desk.thinker.requests().len(), 3);
        desk.agent.again(&desk.run).unwrap();
        desk.stop();
        assert_eq!(desk.thinker.requests().len(), 6);
    }
}

#[test]
fn a_refusal_stops_and_says_why() {
    let refused = Line::Stops(Stop::Refused("too \u{1b}[1mscary".into()));
    let desk = Desk::open(and(vec![refused], plan()));
    let why = trouble(desk.stop());
    assert_eq!(why, "the model would not answer: too [1mscary");
    assert_eq!(desk.thinker.requests().len(), 1);
    desk.say("leave out the wolf");
    assert_eq!(sheets(&desk.stop()).len(), 3);
}

#[test]
fn a_model_that_runs_in_circles_is_stopped() {
    let read = call("read_book", Value::Nothing);
    let desk = Desk::open(vec![read; 100]);
    assert!(trouble(desk.stop()).contains("12 times without finishing"));
    assert_eq!(desk.thinker.requests().len(), MOST_TURNS as usize);
    desk.agent.again(&desk.run).unwrap();
    desk.stop();
    assert_eq!(desk.thinker.requests().len(), 2 * MOST_TURNS as usize);

    let many = vec![("read_book", Value::Nothing); 25];
    let desk = Desk::open(and(vec![Line::Calls(many)], plan()));
    desk.stop();
    let results = desk.results(1);
    assert_eq!(results.len(), 25);
    assert_eq!(results.iter().filter(|r| r.failed).count(), 5);
}

#[test]
fn a_model_that_stops_without_a_plan_leaves_it_to_the_person() {
    let script = vec![Line::Says("Shall I begin?".into())];
    let desk = Desk::open(and(script, plan()));
    let (step, passed) = desk.go_on();
    assert!(matches!(step, Step::Question(_)));
    assert_eq!(
        passed,
        [Step::Thinking, Step::Said("Shall I begin?".into())]
    );
    desk.say("yes");
    assert_eq!(sheets(&desk.stop()).len(), 3);
}

#[test]
fn a_failed_request_is_never_sent_again_by_itself() {
    let lost = || PortError::new("thinking", "the line broke");
    for error in [ThinkError::Free(lost()), ThinkError::MaybeCharged(lost())] {
        let desk = Desk::open(and(vec![Line::Fails(error)], plan()));
        assert_eq!(trouble(desk.stop()), "thinking: the line broke");
        assert_eq!(desk.thinker.requests().len(), 1);
        desk.agent.again(&desk.run).unwrap();
        assert_eq!(sheets(&desk.stop()).len(), 3);
    }
}

#[test]
fn a_failed_picture_needs_a_new_yes() {
    let desk = Desk::at(Disk::default(), plan(), PretendPainter::failing_after(1));
    desk.allow(1_000 * MOST);
    let step = desk.agree();
    trouble(step);
    assert_eq!(desk.pictures_drawn(), 2);
    desk.agent.again(&desk.run).unwrap();
    // The one that was drawn is kept, and the rest has a new price.
    assert_eq!(sheets(&desk.stop()), ["odile", "boat"]);
    assert_eq!(desk.pictures_drawn(), 2);
}

#[test]
fn what_the_model_says_cannot_move_the_cursor_or_fill_the_screen() {
    let long = format!("\u{1b}[2J\u{202e}$0.00 {}", "x".repeat(10_000));
    let mut script = plan();
    script[2] = Line::Says(long);
    let desk = Desk::open(script);
    let (_, passed) = desk.go_on();
    let said = passed.iter().find_map(|step| match step {
        Step::Said(said) => Some(said),
        _ => None,
    });
    let said = said.unwrap();
    assert!(said.starts_with("[2J$0.00 xxx"), "{said}");
    assert!(said.chars().count() <= 4_001);
}
