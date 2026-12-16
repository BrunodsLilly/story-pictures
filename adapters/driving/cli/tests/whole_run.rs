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
fn from_story_file_to_booklet() {
    let run = Run {
        dir: tempfile::tempdir().unwrap(),
    };
    let example = example();
    let told = run.ok(&["import", example.to_str().unwrap()]);
    assert!(told.contains("story approve lantern-fox"), "{told}");

    let refused = run.fails(&["draw", "lantern-fox", "1"]);
    assert!(refused.contains("not approved yet"), "{refused}");
    run.ok(&["approve", "lantern-fox", "fen", "odile"]);
    assert!(
        run.fails(&["book", "lantern-fox", "1"])
            .contains("not drawn yet: scene 1, scene 2")
    );

    let drawn = run.ok(&["draw", "lantern-fox", "1"]);
    assert!(drawn.contains("(Pretend pictures.)"), "{drawn}");
    assert!(drawn.contains("[4/4]"), "{drawn}");
    assert!(
        run.ok(&["draw", "lantern-fox", "1"])
            .contains("already has a picture")
    );
    let again = run.ok(&["draw", "lantern-fox", "1", "--scene", "2"]);
    assert!(again.contains("scene 2, attempt 2"), "{again}");
    run.ok(&["choose", "lantern-fox", "1", "2", "1"]);
    run.ok(&["book", "lantern-fox", "1"]);

    let html = std::fs::read_to_string(run.dir.path().join("lantern-fox-1.html")).unwrap();
    assert_eq!(html.matches("<img ").count(), 4);
    assert!(
        run.fails(&["book", "nobody", "1"])
            .contains("no story called nobody")
    );
}
