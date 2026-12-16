//! Runs the real command on the example story, from file to booklet.

use std::{
    path::{Path, PathBuf},
    process::{Command, Output},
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
    assert!(again.contains("scene 2, attempt 2"), "{again}");
    run.pretend(&["choose", "lantern-fox", "1", "2", "1"]);
    run.pretend(&["book", "lantern-fox", "1"]);

    let html = std::fs::read_to_string(run.dir.path().join("lantern-fox-1.html")).unwrap();
    assert_eq!(html.matches("<img ").count(), 4);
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
    assert!(told.contains("story use lantern-fox 1 3 FILE\n"), "{told}");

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
    assert_eq!(saved("scene-01.png"), pictures[0].1);
    assert_eq!(saved("scene-01-2.png"), pictures[3].1);
    assert_eq!(saved("scene-02.jpg"), pictures[1].1);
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
