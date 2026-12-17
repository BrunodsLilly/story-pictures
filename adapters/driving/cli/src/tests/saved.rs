//! The saved choice, and work shared between providers.

use serde_json::{Value, json};

use super::*;

const TEXT: &str = "Fen woke up. Then she yawned. They went to the river.";

fn book(desk: &Desk) -> String {
    let file = desk.dir.path().join("fen.txt");
    fs::write(&file, TEXT).unwrap();
    file.to_str().unwrap().to_owned()
}

/// Plans two pictures of one character, in the words of either provider.
fn planning(
    calls: fn(&[(&str, &str, Value)]) -> String,
    says: fn(&str) -> String,
) -> impl FnMut(&Value) -> Answer + Send + 'static {
    let cast = json!({"title": "Fen", "style": "soft ink", "cast": [
        {"id": "fen", "kind": "character", "name": "Fen", "description": "a red fox"},
    ]});
    let scene = |first, last, cue| json!({"first": first, "last": last, "moment": format!("Fen {cue}"), "cue": cue, "who": ["fen"]});
    let scenes = json!({"scenes": [scene(1, 2, "she yawned"), scene(3, 3, "the river")]});
    let mut replies = [
        calls(&[("a", "read_book", json!({}))]),
        calls(&[("b", "save_cast", cast), ("c", "save_scenes", scenes)]),
        says("Two pictures."),
    ]
    .into_iter();
    move |_| Answer::Reply(200, replies.next().expect("no more"))
}

fn grok_drawing() -> StandIn {
    let sheet = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../examples/sheets/fen.png");
    let picture = fs::read(sheet).unwrap();
    StandIn::start(Answer::Reply(200, xai::stand_in::picture_reply(&picture)))
}

#[test]
fn claude_plans_and_grok_draws_once_that_is_saved() {
    use anthropic::stand_in::{calls, says};
    let (claude, grok) = (StandIn::answering(planning(calls, says)), grok_drawing());
    let mut desk = Desk::new(drawing(PICTURE));
    desk.anthropic = claude.url().to_owned();
    desk.xai = grok.url().to_owned();
    let file = book(&desk);
    let choose = ["settings", "--thinker", "anthropic", "--painter", "xai"];
    let told = desk.story(&choose, "").unwrap();
    for part in [
        "Thinker: anthropic (Anthropic's Claude Opus 5.5, paid for with your API key)",
        "Painter: xai (xAI's Grok Imagine 2.0, paid for with your API key)",
        "story key set anthropic",
        "story key set xai",
    ] {
        assert!(told.contains(part), "{part} is not in: {told}");
    }

    let out = desk.dir.path().join("fen.html");
    let make = ["make", &file, "--out", out.to_str().unwrap()];
    // Saving is no key and no yes.
    let error = desk.story(&make, "y\ny\n").unwrap_err();
    assert!(error.contains("story key set "), "{error}");
    desk.story(&["key", "set", "anthropic"], "claude-key-1")
        .unwrap();
    desk.story(&["key", "set", "xai"], "grok-key-2").unwrap();
    let told = desk.story(&make, "").unwrap();
    assert!(told.contains("Allow up to"), "{told}");
    assert!(claude.received().is_empty() && grok.received().is_empty());

    let told = desk.story(&make, "y\ny\ny\ny\n\n").unwrap();
    for part in [
        "Planned by Anthropic's Claude Opus 5.5, drawn by xAI's Grok Imagine 2.0.",
        "Reference sheets to draw: Fen. About $0.08. (By xAI's Grok Imagine 2.0.)",
        "Pictures to draw: 2 of 2. About $0.18. (By xAI's Grok Imagine 2.0.)",
        "2 pictures.",
    ] {
        assert!(told.contains(part), "{part} is not in: {told}");
    }
    // Each got its own work and its own key, and Google nothing.
    assert_eq!((claude.received().len(), grok.received().len()), (3, 3));
    for (server, own, other) in [
        (&claude, "claude-key-1", "grok-key-2"),
        (&grok, "grok-key-2", "claude-key-1"),
    ] {
        for request in server.received() {
            assert!(request.head.contains(own) && !request.head.contains(other));
        }
    }
    assert!(desk.google.received().is_empty());
    let settings = fs::read_to_string(desk.dir.path().join("settings.toml")).unwrap();
    assert!(!settings.contains("key-"), "{settings}");
}

#[test]
fn a_flag_wins_over_the_saved_choice_for_one_command() {
    use xai::stand_in::{calls, says};
    let grok = StandIn::answering(planning(calls, says));
    let mut desk = Desk::new(drawing(PICTURE));
    desk.xai = grok.url().to_owned();
    let file = book(&desk);
    let gemini = ["settings", "--thinker", "gemini", "--painter", "gemini"];
    let saved = desk.story(&gemini, "").unwrap();
    desk.story(&["key", "set", "xai"], "grok-key-2").unwrap();
    let make = ["make", &file, "--thinker", "xai", "--painter", "pretend"];
    let told = desk.story(&make, "4\n").unwrap();
    // The most for one answer is a whole window, so three of them are suggested.
    assert!(told.contains("Allow up to $9.00 in all"), "{told}");
    assert!(
        told.contains("pretend/pictures/fen/sheets/fen.svg"),
        "{told}"
    );
    assert_eq!(grok.received().len(), 3);
    assert!(desk.google.received().is_empty());
    let now = desk.story(&["settings"], "").unwrap();
    assert_eq!(saved, format!("Saved.\n{now}"));
}

#[test]
fn a_yes_without_a_question_needs_a_painter_that_was_named() {
    let desk = Desk::prepared(drawing(PICTURE));
    desk.story(&["key", "set"], "test-key-123").unwrap();
    desk.story(&["settings", "--painter", "gemini"], "")
        .unwrap();
    for command in [
        &["draw", "lantern-fox", "1", "--yes"][..],
        &["sheets", "lantern-fox", "--yes"],
    ] {
        let error = desk.story(command, "y\n").unwrap_err();
        assert!(error.contains("--yes --painter gemini"), "{error}");
        assert!(desk.google.received().is_empty());
    }
    // With the question, the saved one is enough: it says who is paid.
    let draw = ["draw", "lantern-fox", "1", "--scene", "1"];
    let told = desk.story(&draw, "n\n").unwrap();
    assert!(told.contains("(By Google's Nano Banana 3.)"), "{told}");
    assert!(desk.google.received().is_empty());
    desk.story(&draw, "y\n").unwrap();
    desk.gemini(&[&draw[..], &["--yes"]].concat(), "").unwrap();
    assert_eq!(desk.google.received().len(), 2);
}

#[test]
fn suggested_commands_find_the_library_they_came_from() {
    let desk = Desk::new(drawing(PICTURE));
    let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../examples/lantern-fox.toml");
    let import = ["import", example.to_str().unwrap()];
    let next = |flags: &[&str]| {
        let told = desk.story(&[flags, &import[..]].concat(), "").unwrap();
        told.lines().last().unwrap().trim().to_owned()
    };
    let approve = "story approve lantern-fox fen odile";
    assert_eq!(next(&[]), approve);
    assert_eq!(next(&["--painter", "xai"]), approve);
    desk.story(&["settings", "--painter", "pretend"], "")
        .unwrap();
    for painter in ["pretend", "none", "xai"] {
        let expected = format!("{approve} --painter {painter}");
        assert_eq!(next(&["--painter", painter]), expected);
    }
    assert_eq!(next(&[]), format!("{approve} --painter pretend"));
}

#[test]
fn settings_that_cannot_be_read_stop_the_work_and_not_the_keys() {
    let desk = Desk::prepared(drawing(PICTURE));
    for text in ["painter = \"acme\"", "painter"] {
        fs::write(desk.dir.path().join("settings.toml"), text).unwrap();
        for command in [&["draw", "lantern-fox", "1"][..], &["settings"]] {
            let error = desk.story(command, "y\n").unwrap_err();
            assert!(error.contains("settings.toml"), "{error}");
        }
        desk.story(&["key", "set", "xai"], "test-key-123").unwrap();
    }
    assert!(desk.google.received().is_empty());
}
