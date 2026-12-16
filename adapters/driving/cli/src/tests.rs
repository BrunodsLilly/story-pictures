//! Runs the commands with the real painter against a local stand-in for Google,
//! a key kept in memory and a temporary library.

use std::path::Path;

use fakes::MemoryKeys;
use gemini::stand_in::{Answer, StandIn};

use super::*;

const PICTURE: &[u8] = b"\xff\xd8\xff\xe0 finished";

struct Desk {
    dir: tempfile::TempDir,
    keys: Arc<MemoryKeys>,
    google: StandIn,
}

impl Desk {
    fn new(google: StandIn) -> Self {
        Self {
            dir: tempfile::tempdir().unwrap(),
            keys: Arc::new(MemoryKeys::default()),
            google,
        }
    }

    /// What the command printed, or its error. `typed` answers any question.
    fn story(&self, words: &[&str], typed: &str) -> Result<String, String> {
        let home = self.dir.path().to_str().unwrap();
        let args = Args::parse_from([&["story", "--home", home][..], words].concat());
        let mut out = Vec::new();
        let result = run(
            args,
            &mut Surroundings {
                out: &mut out,
                input: &mut typed.as_bytes(),
                ask_secret: &|_| Ok(typed.to_owned()),
                keys: self.keys.clone(),
                gemini_url: Some(self.google.url().to_owned()),
            },
        );
        let out = String::from_utf8(out).unwrap();
        result.map(|()| out).map_err(|e| e.to_string())
    }

    fn gemini(&self, words: &[&str], typed: &str) -> Result<String, String> {
        self.story(&[&["--painter", "gemini"], words].concat(), typed)
    }

    /// The example story, imported and approved in the real library.
    fn prepared(google: StandIn) -> Self {
        let desk = Self::new(google);
        let example =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../examples/lantern-fox.toml");
        let told = desk.story(&["import", example.to_str().unwrap()], "");
        let next = "story approve lantern-fox fen odile\n";
        assert!(told.as_ref().unwrap().contains(next), "{told:?}");
        desk.story(&["approve", "lantern-fox", "fen", "odile"], "")
            .unwrap();
        desk
    }
}

#[test]
fn a_real_picture_needs_a_key_and_a_yes() {
    let desk = Desk::prepared(StandIn::drawing(PICTURE));
    let draw = ["draw", "lantern-fox", "1", "--scene", "3"];

    let error = desk.gemini(&draw, "y\n").unwrap_err();
    assert!(error.contains("story key set"), "{error}");
    let told = desk.story(&["key", "set"], "test-key-123\n").unwrap();
    assert!(!told.contains("test-key"), "{told}");

    let told = desk.gemini(&draw, "n\n").unwrap();
    assert!(told.contains("1 to draw, about $0.05.\n"), "{told}");
    assert!(told.contains("Nothing drawn."), "{told}");
    assert!(desk.google.received().is_empty());

    let told = desk.gemini(&draw, "y\n").unwrap();
    assert!(told.contains("scene 3, attempt 1, $0.05: "), "{told}");
    assert!(!told.contains("Pretend"), "{told}");
    let saved = desk
        .dir
        .path()
        .join("pictures/lantern-fox/s01/scene-03.jpg");
    assert_eq!(fs::read(saved).unwrap(), PICTURE);

    // The sheets go in the order the prompt numbers them.
    let received = desk.google.received();
    assert_eq!(received.len(), 1);
    let input = received[0].body["input"].as_array().unwrap();
    let prompt = input[0]["text"].as_str().unwrap();
    assert!(prompt.contains("Attached picture 1 is Fen"), "{prompt}");
    assert!(prompt.contains("Attached picture 2 is Odile"), "{prompt}");
    assert_eq!(input.len(), 3);
    let sheets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../examples/sheets");
    for (sent, file) in input[1..].iter().zip(["fen.png", "odile.png"]) {
        use base64::{Engine, engine::general_purpose::STANDARD};
        let sent = STANDARD.decode(sent["data"].as_str().unwrap()).unwrap();
        assert!(sent == fs::read(sheets.join(file)).unwrap(), "{file}");
    }
}

#[test]
fn the_key_is_never_written_to_the_library() {
    let echo = r#"{"error": {"code": "authentication", "message": "bad test-key-123"}}"#;
    let desk = Desk::prepared(StandIn::start(Answer::Reply(401, echo.into())));
    desk.story(&["key", "set"], "test-key-123").unwrap();
    let error = desk
        .gemini(&["draw", "lantern-fox", "1", "--yes"], "")
        .unwrap_err();
    assert!(error.contains("rejected the API key"), "{error}");
    assert!(!error.contains("test-key"), "{error}");
    // It stopped at the first failure.
    assert_eq!(desk.google.received().len(), 1);

    let mut folders = vec![desk.dir.path().to_owned()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else {
                let bytes = fs::read(&path).unwrap();
                let found = bytes.windows(8).any(|w| w == b"test-key");
                assert!(!found, "{}", path.display());
            }
        }
    }
}

#[test]
fn pretend_pictures_stay_out_of_the_real_library() {
    let desk = Desk::prepared(StandIn::drawing(PICTURE));
    let draw = ["--painter", "pretend", "draw", "lantern-fox", "1"];
    let error = desk.story(&draw, "").unwrap_err();
    assert!(error.contains("no story called lantern-fox"), "{error}");
}

#[test]
fn drawing_needs_a_named_painter() {
    let desk = Desk::prepared(StandIn::drawing(PICTURE));
    desk.story(&["key", "set"], "test-key-123").unwrap();
    let error = desk
        .story(&["draw", "lantern-fox", "1", "--yes"], "y\n")
        .unwrap_err();
    for choice in [
        "--painter pretend",
        "--painter gemini",
        "story prompts lantern-fox 1",
        "story use lantern-fox 1",
    ] {
        assert!(error.contains(choice), "{error}");
    }
    assert!(desk.google.received().is_empty());
}
