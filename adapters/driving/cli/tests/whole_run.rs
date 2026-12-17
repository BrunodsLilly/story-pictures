//! Runs the real command on the example story, from file to booklet.

use std::{
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

struct Run {
    dir: tempfile::TempDir,
}

impl Run {
    fn story(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_story"))
            .current_dir(self.dir.path())
            .env("STORY_HOME", self.dir.path().join("home"))
            .args(args)
            .output()
            .unwrap()
    }

    fn ok(&self, args: &[&str]) -> String {
        let out = self.story(args);
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    }

    fn pretend(&self, args: &[&str]) -> String {
        self.ok(&[&["--painter", "pretend"], args].concat())
    }

    /// With these lines typed at its questions.
    fn typing(&self, args: &[&str], typed: &str) -> String {
        let mut command = Command::new(env!("CARGO_BIN_EXE_story"))
            .current_dir(self.dir.path())
            .env("STORY_HOME", self.dir.path().join("home"))
            .args(["--painter", "pretend"])
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = command.stdin.take().unwrap();
        input.write_all(typed.as_bytes()).unwrap();
        drop(input);
        let out = command.wait_with_output().unwrap();
        assert!(out.status.success(), "{args:?}");
        String::from_utf8(out.stdout).unwrap()
    }

    fn fails(&self, args: &[&str]) -> String {
        let out = self.story(args);
        assert!(!out.status.success(), "{args:?} should fail");
        String::from_utf8(out.stderr).unwrap()
    }
}

fn example() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../examples/lantern-fox.toml")
}

#[test]
fn from_story_file_to_booklet_with_pretend_pictures() {
    let run = Run {
        dir: tempfile::tempdir().unwrap(),
    };
    let example = example();
    let told = run.pretend(&["import", example.to_str().unwrap()]);
    assert!(
        told.contains("story approve lantern-fox fen odile --painter pretend\n"),
        "{told}"
    );

    let refused = run.fails(&["--painter", "pretend", "draw", "lantern-fox", "1"]);
    assert!(refused.contains("not approved yet"), "{refused}");
    run.pretend(&["approve", "lantern-fox", "fen", "odile"]);
    assert!(
        run.fails(&["--painter", "pretend", "book", "lantern-fox", "1"])
            .contains("not drawn yet: scene 1, scene 2")
    );

    let drawn = run.pretend(&["draw", "lantern-fox", "1"]);
    assert!(drawn.contains("(Pretend pictures.)"), "{drawn}");
    assert!(drawn.contains("[4/4]"), "{drawn}");
    assert!(
        run.pretend(&["draw", "lantern-fox", "1"])
            .contains("already has a picture")
    );
    let again = run.pretend(&["draw", "lantern-fox", "1", "--scene", "2"]);
    assert!(
        again.contains("scene 2 (one-stone-two-stones), attempt 2"),
        "{again}"
    );
    let told = run.pretend(&["choose", "lantern-fox", "1", "2", "1"]);
    assert!(told.contains("scene 2 (one-stone-two-stones)"), "{told}");
    run.pretend(&["book", "lantern-fox", "1"]);

    let read = |name: &str| std::fs::read_to_string(run.dir.path().join(name)).unwrap();
    for name in ["lantern-fox-1.html", "lantern-fox-1-screen.html"] {
        let html = read(name);
        assert_eq!(html.matches("<img ").count(), 4);
        assert!(html.contains("held the lantern <em>high</em>"));
        assert!(html.contains("<blockquote>Hop on the round one,<br>"));
        assert!(!html.contains("Turn here at"));
    }
    let only = ["book", "lantern-fox", "1", "--pictures-only", "--out"];
    run.pretend(&[&only[..], &["bare.html"]].concat());
    for name in ["bare.html", "bare-screen.html"] {
        let html = read(name);
        assert_eq!(html.matches("Turn here at").count(), 4);
        assert!(!html.contains("held the lantern"));
    }
    assert!(
        run.fails(&["--painter", "pretend", "book", "nobody", "1"])
            .contains("no story called nobody")
    );
}

#[test]
fn from_story_file_to_booklet_by_hand() {
    let run = Run {
        dir: tempfile::tempdir().unwrap(),
    };
    let told = run.ok(&["import", example().to_str().unwrap()]);
    assert!(
        told.ends_with("story approve lantern-fox fen odile\n"),
        "{told}"
    );
    let refused = run.fails(&["prompts", "lantern-fox", "1"]);
    assert!(refused.contains("not approved yet"), "{refused}");
    run.ok(&["approve", "lantern-fox", "fen", "odile"]);

    // Each sheet's full path has its own line, in the order the prompt numbers them.
    let told = run.ok(&["prompts", "lantern-fox", "1", "--scene", "3"]);
    let sheets: Vec<&str> = told.lines().filter(|l| l.starts_with('/')).collect();
    assert_eq!(sheets.len(), 2, "{told}");
    let originals = example().with_file_name("sheets");
    for (sheet, original) in sheets.iter().zip(["fen.png", "odile.png"]) {
        assert!(
            std::fs::read(sheet).unwrap() == std::fs::read(originals.join(original)).unwrap(),
            "{sheet}"
        );
    }
    assert!(
        told.contains("\nDraw one picture: Odile the owl leans"),
        "{told}"
    );
    assert!(
        told.contains("\n- Attached picture 1 is Fen: A small"),
        "{told}"
    );
    assert!(
        told.contains("\n- Attached picture 2 is Odile: A round"),
        "{told}"
    );
    assert!(
        told.contains("story use lantern-fox 1 who-is-carrying-the FILE\n"),
        "{told}"
    );

    // The content decides, not the file's name.
    let pictures: [(&str, &[u8]); 4] = [
        ("one.png", b"\x89PNG\r\n\x1a\n one"),
        ("two.png", b"\xff\xd8\xff\xe0 two"),
        ("three.webp", b"RIFF....WEBPVP8 three"),
        ("four", b"\x89PNG\r\n\x1a\n four"),
    ];
    for (scene, (name, bytes)) in (1..).zip(pictures) {
        let file = run.dir.path().join(name);
        std::fs::write(&file, bytes).unwrap();
        let told = run.ok(&["use", "lantern-fox", "1", &scene.to_string(), name]);
        assert!(told.contains("attempt 1, made by hand: /"), "{told}");
        assert_eq!(std::fs::read(&file).unwrap(), bytes);
    }
    let told = run.ok(&["prompts", "lantern-fox", "1"]);
    assert!(told.contains("story book lantern-fox 1\n"), "{told}");

    // A second picture leaves the first one alone.
    let told = run.ok(&["use", "lantern-fox", "1", "1", "four"]);
    assert!(told.contains("attempt 2"), "{told}");
    let folder = run.dir.path().join("home/pictures/lantern-fox/s01");
    let saved = |name: &str| std::fs::read(folder.join(name)).unwrap();
    assert_eq!(saved("and-the-little-flame.png"), pictures[0].1);
    assert_eq!(saved("and-the-little-flame-2.png"), pictures[3].1);
    assert_eq!(saved("one-stone-two-stones.jpg"), pictures[1].1);
    run.ok(&["choose", "lantern-fox", "1", "1", "1"]);

    run.ok(&["book", "lantern-fox", "1"]);
    let html = std::fs::read_to_string(run.dir.path().join("lantern-fox-1.html")).unwrap();
    for kind in ["png", "jpeg", "webp"] {
        assert!(html.contains(&format!("src=\"data:image/{kind};base64,")));
    }
    assert_eq!(html.matches("<img ").count(), 4);
    assert!(!run.dir.path().join("home/pretend").exists());
}

#[test]
fn a_bad_file_or_scene_is_one_clear_line() {
    let run = Run {
        dir: tempfile::tempdir().unwrap(),
    };
    run.ok(&["import", example().to_str().unwrap()]);
    run.ok(&["approve", "lantern-fox", "fen", "odile"]);
    std::fs::write(run.dir.path().join("notes.png"), "hello").unwrap();
    std::fs::write(run.dir.path().join("ok.png"), b"\x89PNG\r\n\x1a\n").unwrap();
    for (scene, file, expected) in [
        ("1", "gone.png", "story: gone.png: No such file"),
        (
            "1",
            "notes.png",
            "story: notes.png: not a PNG, JPEG or WebP picture",
        ),
        ("9", "ok.png", "story: there is no scene 9"),
    ] {
        let error = run.fails(&["use", "lantern-fox", "1", scene, file]);
        assert!(error.starts_with(expected), "{error}");
        assert_eq!(error.lines().count(), 1, "{error}");
    }
}

const EATS: &str = "[[scenes]]\nmoment = \"Fen eats a plum.\"\ncue = \"yum\"\nwith = [\"fen\"]\n\n";

#[test]
fn a_scene_put_in_the_middle_takes_no_picture_from_another() {
    let run = Run {
        dir: tempfile::tempdir().unwrap(),
    };
    run.pretend(&["import", example().to_str().unwrap()]);
    run.pretend(&["approve", "lantern-fox", "fen", "odile"]);
    run.pretend(&["draw", "lantern-fox", "1"]);

    // The example, with a new scene before its third.
    let text = std::fs::read_to_string(example()).unwrap();
    let sheets = example().with_file_name("sheets");
    let text = text.replace("\"sheets/", &format!("\"{}/", sheets.display()));
    let (third, _) = text.match_indices("[[scenes]]").nth(2).unwrap();
    let edited = format!("{}{EATS}{}", &text[..third], &text[third..]);
    let file = run.dir.path().join("edited.toml");
    let import = |text: &str| {
        std::fs::write(&file, text).unwrap();
        run.pretend(&["import", "edited.toml"])
    };
    let told = import(&edited);
    assert!(told.contains("5 scenes.\nNew: scene 3 (yum).\n"), "{told}");
    let scenes = run.pretend(&["scenes", "lantern-fox", "1"]);
    let lines: Vec<Vec<&str>> = scenes
        .lines()
        .skip(2)
        .map(|l| l.split_whitespace().take(4).collect())
        .collect();
    assert_eq!(
        lines,
        [
            ["1", "and-the-little-flame", "attempt", "1/1"],
            ["2", "one-stone-two-stones", "attempt", "1/1"],
            ["3", "yum", "no", "picture"],
            ["4", "who-is-carrying-the", "attempt", "1/1"],
            ["5", "and-neither-of-them", "attempt", "1/1"],
        ]
    );
    let drawn = run.pretend(&["draw", "lantern-fox", "1"]);
    assert!(drawn.contains("[1/1] scene 3 (yum), attempt 1"), "{drawn}");
    // By its number now, or by its id.
    for scene in ["4", "who-is-carrying-the"] {
        let told = run.pretend(&["draw", "lantern-fox", "1", "--scene", scene]);
        assert!(told.contains("scene 4 (who-is-carrying-the)"), "{told}");
    }

    // A new moment and a new cue could be another scene, so it asks.
    let reworded = edited
        .replace("Fen eats a plum.", "Fen naps.")
        .replace("\"yum\"", "\"zzz\"");
    std::fs::write(&file, &reworded).unwrap();
    let error = run.fails(&["--painter", "pretend", "import", "edited.toml"]);
    assert!(error.contains("cannot tell if scene 3"), "{error}");
    assert!(error.contains("id = \"yum\""), "{error}");
    assert_eq!(error.lines().count(), 1, "{error}");

    let told = import(&text);
    assert!(told.contains("No longer in the story: yum."), "{told}");
    let picture = run
        .dir
        .path()
        .join("home/pretend/pictures/lantern-fox/s01/yum.svg");
    assert!(picture.exists());
    assert!(import(&edited).contains("5 scenes."));
    let told = run.pretend(&["draw", "lantern-fox", "1"]);
    assert!(told.contains("already has a picture"), "{told}");
}

#[test]
fn sheets_are_drawn_by_a_command_of_their_own() {
    let run = Run {
        dir: tempfile::tempdir().unwrap(),
    };
    run.pretend(&["import", example().to_str().unwrap()]);
    let refused = run.fails(&["sheets", "lantern-fox"]);
    assert!(refused.contains("say who draws"), "{refused}");
    // Only the wood has none.
    let told = run.pretend(&["sheets", "lantern-fox"]);
    assert!(
        told.contains("1 to draw, about $0.00: birch-wood. (Pretend"),
        "{told}"
    );
    assert!(told.contains("[1/1] birch-wood: /"), "{told}");
    let next = "story approve lantern-fox birch-wood --painter pretend\n";
    assert!(told.ends_with(next), "{told}");
    let told = run.pretend(&["sheets", "lantern-fox"]);
    assert!(told.contains("already has a sheet"), "{told}");

    run.pretend(&["approve", "lantern-fox", "fen", "odile", "birch-wood"]);
    let told = run.pretend(&["sheets", "lantern-fox", "birch-wood"]);
    assert!(told.contains("birch-wood-2.svg"), "{told}");
    let refused = run.fails(&["--painter", "pretend", "draw", "lantern-fox", "1"]);
    assert!(refused.contains("birch-wood is not approved"), "{refused}");
}

const TEXT: &str = "Fen the fox woke under the old oak. She stretched, and she yawned.\n\n\
    \"Good morning,\" said Odile the owl. They went to the river. The water was *cold*.\n";

#[test]
fn a_plain_text_becomes_a_booklet_for_free() {
    let run = Run {
        dir: tempfile::tempdir().unwrap(),
    };
    let file = run.dir.path().join("Fen & Odile.txt");
    std::fs::write(&file, TEXT).unwrap();
    let file = file.to_str().unwrap();
    let refused = run.fails(&["make", file]);
    assert!(refused.contains("--thinker gemini"), "{refused}");
    let refused = run.fails(&["--painter", "gemini", "make", file, "--thinker", "pretend"]);
    assert!(refused.contains("use the pretend painter"), "{refused}");

    let make = ["make", file, "--thinker", "pretend", "--words", "12"];
    // Nobody answers, so it stops at the sheet.
    let told = run.pretend(&make);
    assert!(
        told.contains("The model says:\n  | I only pretend"),
        "{told}"
    );
    assert!(told.contains(": 3 pictures for 28 words"), "{told}");
    assert!(told.contains("[1/1] sheet for Someone: /"), "{told}");
    assert!(told.contains("Approve this picture?"), "{told}");
    assert!(told.contains("Run the same command to go on."), "{told}");

    let told = run.typing(&make, "no\na blue hat\ny\n");
    assert!(!told.contains("cost"), "{told}");
    assert!(told.contains("coat; a blue hat"), "{told}");
    assert!(told.contains("[3/3] scene 3"), "{told}");
    assert!(told.contains("fen-odile-1.html"), "{told}");
    for name in ["fen-odile-1.html", "fen-odile-1-screen.html"] {
        let page = std::fs::read_to_string(run.dir.path().join(name)).unwrap();
        assert!(page.contains("They went to the river."), "{name}");
    }
    // The plain commands work on the same story.
    let told = run.pretend(&["scenes", "fen-odile", "1"]);
    assert!(told.contains("attempt 1/1"), "{told}");

    // Another look leaves the pictures as they are, and says so.
    let out = run.story(&[&["--painter", "pretend"], &make[..]].concat());
    assert!(out.stderr.is_empty());
    run.typing(&make, "a red scarf\ny\n\n");
    let out = run.story(&["--painter", "pretend", "book", "fen-odile", "1"]);
    let note = String::from_utf8(out.stderr).unwrap();
    assert!(note.starts_with("Note: scene 1 ("), "{note}");
}

#[test]
fn another_session_of_a_story_leaves_its_approved_sheets_alone() {
    let run = Run {
        dir: tempfile::tempdir().unwrap(),
    };
    run.pretend(&["import", example().to_str().unwrap()]);
    run.pretend(&["approve", "lantern-fox", "fen", "odile"]);
    let folder = "home/pretend/pictures/lantern-fox/sheets";
    let files = || {
        let files = std::fs::read_dir(run.dir.path().join(folder)).unwrap();
        let mut names: Vec<_> = files.map(|f| f.unwrap().file_name()).collect();
        names.sort();
        names
    };
    assert_eq!(files(), ["fen.png", "odile.png"]);

    std::fs::write(run.dir.path().join("two.txt"), TEXT).unwrap();
    let make = "make two.txt --thinker pretend --story lantern-fox --session 2 --words 12";
    let make: Vec<_> = make.split(' ').collect();
    let told = run.typing(&make, "y\n\n");
    let style = "Style: Soft watercolor children's picture book";
    assert!(told.contains(style), "{told}");
    assert!(told.contains("sheets to draw: Someone. About"), "{told}");
    assert_eq!(told.matches("Approve this picture?").count(), 1, "{told}");
    assert!(told.contains("lantern-fox-2.html"), "{told}");
    assert_eq!(files(), ["fen.png", "odile.png", "someone.svg"]);
    // Session 1 can be drawn, so its sheets are still approved.
    let drawn = run.pretend(&["draw", "lantern-fox", "1"]);
    assert!(drawn.contains("[4/4]"), "{drawn}");

    // A wish may change a look that was approved.
    let told = run.typing(&make, "a red scarf\ny\n\n");
    assert!(told.contains("coat; a red scarf"), "{told}");
    assert!(told.contains("sheets to draw: Someone. About"), "{told}");
}

#[test]
fn a_saved_choice_works_without_flags_and_a_flag_still_wins() {
    let run = Run {
        dir: tempfile::tempdir().unwrap(),
    };
    std::fs::write(run.dir.path().join("fen.txt"), TEXT).unwrap();
    let make = ["make", "fen.txt"];
    let settings = run.ok(&["settings"]);
    assert!(settings.contains("Thinker: nobody"), "{settings}");
    assert!(settings.contains("Painter: nobody"), "{settings}");
    assert!(run.fails(&make).contains("say who thinks and who draws"));

    // One at a time, and each leaves the other alone.
    run.ok(&["settings", "--thinker", "pretend"]);
    assert!(run.fails(&make).contains("say who thinks and who draws"));
    let told = run.ok(&["settings", "--painter", "pretend"]);
    assert!(told.contains("Thinker: pretend"), "{told}");
    assert!(told.contains("Painter: pretend"), "{told}");
    assert_eq!(run.ok(&["settings"]), told.replace("Saved.\n", ""));

    let out = run.story(&make);
    let told = String::from_utf8(out.stdout).unwrap();
    assert!(
        told.contains(
            "Planned by the pretend thinker (only counts words), drawn by the pretend painter"
        ),
        "{told}"
    );
    assert!(told.contains("home/pretend/pictures/fen/sheets"), "{told}");
    // Nobody named this library in the command.
    let note = String::from_utf8(out.stderr).unwrap();
    assert!(note.contains("library of pretend pictures"), "{note}");
    run.ok(&["scenes", "fen", "1"]);
    let out = run.story(&["--painter", "pretend", "scenes", "fen", "1"]);
    assert!(out.status.success() && out.stderr.is_empty());

    // Every other painter, and nobody, work in the real library.
    for painter in ["none", "gemini", "xai"] {
        let error = run.fails(&["--painter", painter, "scenes", "fen", "1"]);
        assert!(error.contains("no story called fen"), "{error}");
    }
    let error = run.fails(&["make", "fen.txt", "--painter", "xai"]);
    assert!(error.contains("not worth real pictures"), "{error}");
    let error = run.fails(&["make", "fen.txt", "--thinker", "none"]);
    assert!(error.contains("say who thinks"), "{error}");
    let error = run.fails(&["settings", "--painter", "xai"]);
    assert!(error.contains("not worth real pictures"), "{error}");
    // Claude makes no pictures.
    let error = run.fails(&["settings", "--painter", "anthropic"]);
    assert!(error.contains("pretend, gemini, xai, none"), "{error}");

    let told = run.ok(&["settings", "--thinker", "none", "--painter", "none"]);
    assert_eq!(told.matches("nobody saved").count(), 2, "{told}");
    assert!(run.fails(&make).contains("say who thinks and who draws"));
}

/// Pages of 4, 4, 13 and 3 words, with a refrain.
const PAGES: &str = "Up, Tom!\nHop, hop.\n\nBath, Tom!\nHop, hop.\n\nBig duck. Red duck.\n\
    Wet duck. Shy duck.\nQuack, quack, quack, quack, quack!\n\nNight-night, Tom.\nHop.\n";

#[test]
fn a_toddlers_book_has_a_picture_for_each_page_and_stays_a_toddlers() {
    let run = Run {
        dir: tempfile::tempdir().unwrap(),
    };
    std::fs::write(run.dir.path().join("tom.txt"), PAGES).unwrap();
    let make = |more: &str, typed: &str| {
        let words = format!("make tom.txt --thinker pretend{more}");
        run.typing(&words.split(' ').collect::<Vec<_>>(), typed)
    };
    let refused = |more: &str| {
        let words = format!("--painter pretend make tom.txt --thinker pretend{more}");
        run.fails(&words.split(' ').collect::<Vec<_>>())
    };
    assert!(refused(" --words 8").contains("10 to 500 words, not 8"));
    assert!(refused(" --words 2 --for toddler").contains("3 to 500 words, not 2"));
    assert!(refused(" --for baby").contains("child, toddler"));

    let told = make(" --for toddler", "y\n\n");
    assert!(told.contains("\nFor a toddler: "), "{told}");
    assert!(told.contains("about 8 words.\n"), "{told}");
    assert!(told.contains(": 4 pictures for 24 words"), "{told}");
    for words in ["1    4", "2    4", "3   13", "4    3"] {
        assert!(told.contains(&format!("\n  {words} words  ")), "{told}");
    }
    assert!(told.contains("[4/4] scene 4"), "{told}");
    let read = |name: &str| std::fs::read_to_string(run.dir.path().join(name)).unwrap();
    let large = "Large letters and a whole line for each of the author's";
    for name in ["tom-1.html", "tom-1-screen.html"] {
        let page = read(name);
        assert!(page.contains("<p>Bath, Tom!<br>Hop, hop.</p>"), "{name}");
        assert!(page.contains(large), "{name}");
    }

    // Later, without naming it: the same book, and nothing to draw.
    let told = make("", "");
    assert!(told.contains("\nFor a toddler: "), "{told}");
    assert!(told.contains("The look that is saved stays"), "{told}");
    assert!(told.contains(": 4 pictures for 24 words"), "{told}");
    assert!(!told.contains("to draw"), "{told}");
    let print = read("tom-1.html");
    run.pretend(&["book", "tom", "1"]);
    assert_eq!(read("tom-1.html"), print);

    // A planned book stays what it is, either way.
    let error = refused(" --for child");
    assert!(
        error.contains("is planned for a toddler, and stays"),
        "{error}"
    );
    let told = make(" --story older", "y\n\n");
    assert!(!told.contains("toddler"), "{told}");
    assert!(told.contains(": 1 pictures for 24 words"), "{told}");
    assert!(!read("older-1.html").contains(large));
    let error = refused(" --story older --for toddler");
    assert!(
        error.contains("is planned for a child, and stays"),
        "{error}"
    );
    assert_eq!(error.lines().count(), 1, "{error}");
}
