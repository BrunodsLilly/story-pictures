//! Runs the commands with the paid providers against local stand-ins, keys kept
//! in memory and a temporary library.

mod saved;

use std::path::Path;

use fakes::MemoryKeys;
use gemini::stand_in::{Answer, StandIn, calls, drawing, picture_reply, says};
use https::stand_in::nobody;

use super::*;

const PICTURE: &[u8] = b"\xff\xd8\xff\xe0 finished";

struct Desk {
    dir: tempfile::TempDir,
    keys: Arc<MemoryKeys>,
    google: StandIn,
    anthropic: String,
    xai: String,
}

impl Desk {
    fn new(google: StandIn) -> Self {
        Self {
            dir: tempfile::tempdir().unwrap(),
            keys: Arc::new(MemoryKeys::default()),
            google,
            // Never their real addresses.
            anthropic: nobody(),
            xai: nobody(),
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
                open: &|picture| fs::metadata(picture).map(|_| ()),
                keys: self.keys.clone(),
                elsewhere: HashMap::from([
                    (Paid::Gemini, self.google.url().to_owned()),
                    (Paid::Anthropic, self.anthropic.clone()),
                    (Paid::Xai, self.xai.clone()),
                ]),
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
    let desk = Desk::prepared(drawing(PICTURE));
    let draw = ["draw", "lantern-fox", "1", "--scene", "3"];

    let error = desk.gemini(&draw, "y\n").unwrap_err();
    assert!(error.contains("story key set"), "{error}");
    let told = desk.story(&["key", "set"], "test-key-123\n").unwrap();
    assert!(!told.contains("test-key"), "{told}");

    let told = desk.gemini(&draw, "n\n").unwrap();
    assert!(
        told.contains("1 to draw, about $0.05. (By Google's Nano Banana 3.)\n"),
        "{told}"
    );
    assert!(told.contains("Nothing drawn."), "{told}");
    assert!(desk.google.received().is_empty());

    let told = desk.gemini(&draw, "y\n").unwrap();
    assert!(
        told.contains("scene 3 (who-is-carrying-the), attempt 1, $0.05: "),
        "{told}"
    );
    assert!(!told.contains("Pretend"), "{told}");
    let saved = desk
        .dir
        .path()
        .join("pictures/lantern-fox/s01/who-is-carrying-the.jpg");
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
    let desk = Desk::prepared(drawing(PICTURE));
    let draw = ["--painter", "pretend", "draw", "lantern-fox", "1"];
    let error = desk.story(&draw, "").unwrap_err();
    assert!(error.contains("no story called lantern-fox"), "{error}");
}

#[test]
fn drawing_needs_a_named_painter() {
    let desk = Desk::prepared(drawing(PICTURE));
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

/// As heavy as the sheets that image models make: 5 to 7 MB.
fn heavy_png() -> Vec<u8> {
    let mut seed = 7_u32;
    let picture = image::RgbImage::from_fn(1_600, 1_300, |_, _| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let [a, b, c, _] = seed.to_be_bytes();
        image::Rgb([a, b, c])
    });
    let mut bytes = io::Cursor::new(Vec::new());
    picture
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    bytes.into_inner()
}

#[test]
fn a_scene_full_of_heavy_sheets_fits_in_one_request() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let desk = Desk::new(drawing(PICTURE));
    let sheet = heavy_png();
    assert!((5_000_000..7_000_000).contains(&sheet.len()));
    let mut story =
        "story = \"crowd\"\ntitle = \"Crowd\"\nstyle = \"ink\"\nsession = 1\n".to_owned();
    let names = ["ann", "bob", "cat", "dan", "hill", "lake", "barn"];
    for (i, name) in names.iter().enumerate() {
        fs::write(desk.dir.path().join(format!("{name}.png")), &sheet).unwrap();
        let kind = if i < 4 { "character" } else { "place" };
        story += &format!(
            "[[subjects]]\nid = \"{name}\"\nname = \"{name}\"\nkind = \"{kind}\"\n\
             description = \"d\"\nsheet = \"{name}.png\"\n"
        );
    }
    story += &format!("[[scenes]]\nmoment = \"All meet.\"\ncue = \"hello\"\nwith = {names:?}\n");
    let file = desk.dir.path().join("crowd.toml");
    fs::write(&file, story).unwrap();
    desk.story(&["import", file.to_str().unwrap()], "").unwrap();
    desk.story(&[&["approve", "crowd"], &names[..]].concat(), "")
        .unwrap();
    desk.story(&["key", "set"], "test-key-123").unwrap();
    desk.gemini(&["draw", "crowd", "1", "--yes"], "").unwrap();

    let received = desk.google.received();
    assert_eq!(received.len(), 1);
    // Even these, the hardest to compress, take less than half of the 20 MB.
    let size = received[0].body.to_string().len();
    assert!(size < 10_000_000, "{size}");
    let sent = &received[0].body["input"].as_array().unwrap()[1..];
    assert_eq!(sent.len(), names.len());
    for item in sent {
        assert_eq!(item["mime_type"], "image/jpeg");
        let copy = STANDARD.decode(item["data"].as_str().unwrap()).unwrap();
        let copy = image::load_from_memory(&copy).unwrap();
        assert!(copy.width().max(copy.height()) <= 1_536);
    }
    // The saved sheets are whole, and still approved.
    for name in names {
        let saved = format!("pictures/crowd/sheets/{name}.png");
        assert!(fs::read(desk.dir.path().join(saved)).unwrap() == sheet);
    }
    let told = desk.story(&["import", file.to_str().unwrap()], "").unwrap();
    assert!(!told.contains("approve"), "{told}");
}

/// A model in the documented shape that plans a book of two pictures, and adds
/// one thing for each wish. The painter is at the same address, as at Google.
fn thinking_and_drawing() -> StandIn {
    use serde_json::json;
    let cast = |looks: &str| {
        json!({"title": "Fen", "style": "soft ink", "cast": [
            {"id": "fen", "kind": "character", "name": "Fen", "description": looks},
        ]})
    };
    let scene = |first, last, cue| json!({"first": first, "last": last, "moment": format!("Fen {cue}"), "cue": cue, "who": ["fen"]});
    let scenes = json!({"scenes": [scene(1, 2, "she yawned"), scene(3, 3, "the river")]});
    let replies = [
        calls(&[("a", "read_book", json!({}))]),
        calls(&[
            ("b", "save_cast", cast("a red fox")),
            ("c", "save_scenes", scenes),
        ]),
        says("Two pictures."),
        calls(&[("d", "save_cast", cast("an old red fox"))]),
        says("Fen is old now."),
    ];
    let mut replies = replies.into_iter();
    // A real one, because it is opened again to be sent along with a scene.
    let sheet = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../examples/sheets/fen.png");
    let picture = picture_reply(&fs::read(sheet).unwrap());
    StandIn::answering(move |body| {
        let reply = if body["tools"].is_array() {
            replies.next().unwrap()
        } else {
            picture.clone()
        };
        Answer::Reply(200, reply)
    })
}

#[test]
fn a_book_is_made_with_gemini_alone_and_a_yes_for_everything_paid() {
    let desk = Desk::new(thinking_and_drawing());
    let file = desk.dir.path().join("fen.txt");
    fs::write(
        &file,
        "Fen woke up. Then she yawned. They went to the river.",
    )
    .unwrap();
    let out = desk.dir.path().join("fen.html");
    let (file, out) = (file.to_str().unwrap(), out.to_str().unwrap());
    let make = [
        "make",
        file,
        "--thinker",
        "gemini",
        "--words",
        "10",
        "--out",
        out,
    ];
    let error = desk.gemini(&make, "y\ny\ny\n").unwrap_err();
    assert!(error.contains("story key set gemini"), "{error}");
    desk.story(&["key", "set"], "test-key-123").unwrap();

    let told = desk.gemini(&make, "").unwrap();
    assert!(told.contains("Allow up to $1.00 in all"), "{told}");
    assert!(told.ends_with("Run the same command to go on.\n"), "{told}");
    assert!(desk.google.received().is_empty());

    let typed = "ten\n0.60\ny\no\nmake her older\ny\ny\ny\n\n";
    let told = desk.gemini(&make, typed).unwrap();
    for part in [
        "Type an amount in dollars",
        "Up to $0.60 for thinking.",
        "Fen: 2 pictures for 11 words",
        "Reference sheets to draw: Fen. About $0.05.",
        "The sheet for Fen: ",
        "  | Fen is old now.",
        "Pictures to draw: 2 of 2. About $0.1",
        "These: 1, 2.",
        "2 pictures.",
        "Thinking cost $0.0",
    ] {
        assert!(told.contains(part), "{part} is not in: {told}");
    }
    assert!(!told.contains("test-key"), "{told}");
    // Five answers, a sheet drawn twice and two pictures.
    let received = desk.google.received();
    let (thoughts, drawings): (Vec<_>, Vec<_>) =
        received.iter().partition(|r| r.body["tools"].is_array());
    assert_eq!((thoughts.len(), drawings.len()), (5, 4));
    let page = fs::read_to_string(out).unwrap();
    assert!(page.contains("They went to the river."));

    // It is all saved, so it costs nothing to look at again.
    let told = desk.gemini(&make, "").unwrap();
    assert!(told.contains("2 pictures."), "{told}");
    assert_eq!(desk.google.received().len(), 9);
}

#[test]
fn the_thinker_and_the_painter_are_chosen_apart() {
    let desk = Desk::new(thinking_and_drawing());
    let file = desk.dir.path().join("fen.txt");
    fs::write(
        &file,
        "Fen woke up. Then she yawned. They went to the river.",
    )
    .unwrap();
    let make = ["make", file.to_str().unwrap()];
    for choice in [&[][..], &["--painter", "gemini"], &["--thinker", "gemini"]] {
        let error = desk.story(&[&make, choice].concat(), "y\ny\n").unwrap_err();
        assert!(error.contains("say who thinks and who draws"), "{error}");
    }
    assert!(desk.google.received().is_empty());

    desk.story(&["key", "set"], "test-key-123").unwrap();
    let mixed = ["--painter", "pretend", "--thinker", "gemini"];
    let told = desk.story(&[&make, &mixed[..]].concat(), "y\n").unwrap();
    // Thinking is paid for, and the cards are free.
    assert!(
        told.contains("pretend/pictures/fen/sheets/fen.svg"),
        "{told}"
    );
    assert_eq!(desk.google.received().len(), 3);
}

#[test]
fn a_file_that_is_no_text_is_refused_before_anything_is_asked() {
    let desk = Desk::new(drawing(PICTURE));
    let file = desk.dir.path().join("….pdf");
    fs::write(&file, PICTURE).unwrap();
    let name = file.to_str().unwrap();
    let make = ["--painter", "pretend", "make", name, "--thinker", "pretend"];
    let error = desk.story(&make, "").unwrap_err();
    assert!(error.contains("this is not plain text"), "{error}");
    fs::write(&file, "\u{feff}Hi.").unwrap();
    let error = desk.story(&make, "").unwrap_err();
    assert!(error.contains("--story"), "{error}");
    let told = desk.story(&[&make[..], &["--story", "hi"]].concat(), "");
    assert!(told.unwrap().contains("1 pictures for 1 words"));
}

#[test]
fn a_plain_yes_or_no_to_a_finished_book_sends_nothing() {
    let desk = Desk::new(thinking_and_drawing());
    let file = desk.dir.path().join("fen.txt");
    fs::write(
        &file,
        "Fen woke up. Then she yawned. They went to the river.",
    )
    .unwrap();
    let out = desk.dir.path().join("fen.html");
    let (file, out) = (file.to_str().unwrap(), out.to_str().unwrap());
    let make = ["make", file, "--thinker", "gemini", "--out", out];
    desk.story(&["key", "set"], "test-key-123").unwrap();
    // A yes counts in any case at the other stops too.
    let told = desk.gemini(&make, "y\nYes.\nYES\ny\nno\n").unwrap();
    assert!(told.ends_with("(Return alone finishes): "), "{told}");
    // Three answers, a sheet and two pictures.
    let sent = desk.google.received().len();
    assert_eq!(sent, 6);

    for typed in [
        "n", "N", "no", "No.", "nothing", "Nothing.", "y\nno", "Yes.\n",
    ] {
        // With a limit ready to be accepted, should it ask for one.
        let told = desk.gemini(&make, &format!("{typed}\ny\ny\n")).unwrap();
        assert!(!told.contains("Thinking"), "{typed}: {told}");
        let asked = told.contains("What should change?");
        assert_eq!(asked, typed.to_lowercase().starts_with('y'), "{typed}");
        assert_eq!(desk.google.received().len(), sent, "{typed}");
    }

    // Anything else is a wish, and is sent as it was typed.
    let told = desk.gemini(&make, "yes\nNo hat.\ny\n").unwrap();
    assert!(told.contains("Fen is old now."), "{told}");
    let body = desk.google.received()[sent].body.to_string();
    assert!(body.contains("The parent says:\\nNo hat."), "{body}");
}

#[test]
fn yes_and_no_answer_a_question_of_the_models() {
    let ask = |id| calls(&[(id, "ask_person", serde_json::json!({"question": "A girl?"}))]);
    let mut replies = [ask("a"), ask("b"), ask("c")].into_iter();
    let google = StandIn::answering(move |_| Answer::Reply(200, replies.next().unwrap()));
    let desk = Desk::new(google);
    let file = desk.dir.path().join("fen.txt");
    fs::write(&file, "Fen woke up.").unwrap();
    desk.story(&["key", "set"], "test-key-123").unwrap();
    let make = ["make", file.to_str().unwrap(), "--thinker", "gemini"];
    desk.gemini(&make, "y\nNo.\nyes\n\n").unwrap();
    let received = desk.google.received();
    assert_eq!(received.len(), 3);
    for (request, answer) in received[1..].iter().zip(["No.", "yes"]) {
        let said = request.body["input"].as_array().unwrap().last().unwrap();
        let said = said["content"][0]["text"].as_str().unwrap();
        assert!(
            said.ends_with(&format!("The parent says:\n{answer}")),
            "{said}"
        );
    }
}

/// The site from the real `examples/`, as GitHub builds it.
#[test]
fn the_site_is_built_from_the_examples_and_every_link_leads_to_a_file() {
    let desk = Desk::new(drawing(PICTURE));
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../examples");
    let out = desk.dir.path().join("dist");
    let told = desk.story(
        &[
            "site",
            "--examples",
            examples.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ],
        "",
    );
    assert!(told.unwrap().starts_with("Wrote 56 files."));
    // No library was opened.
    assert!(!desk.dir.path().join("library.db").exists());

    let pages = [
        "index.html",
        "oz-chapter-1/index.html",
        "chair-for-the-dragon/index.html",
    ];
    let mut pictures = 0;
    for page in pages {
        let html = fs::read_to_string(out.join(page)).unwrap();
        assert!(!html.to_lowercase().contains("<script"), "{page}");
        let folder = out.join(page).parent().unwrap().to_owned();
        for kind in ["href=\"", "src=\""] {
            for link in html
                .split(kind)
                .skip(1)
                .map(|rest| rest.split('"').next().unwrap())
            {
                let outside = [
                    "https://github.com/BrunodsLilly/",
                    "https://brunodslilly.github.io",
                ];
                if outside.iter().any(|start| link.starts_with(start)) || link == "data:," {
                    continue;
                }
                assert!(
                    !link.contains(':') && !link.starts_with('/'),
                    "{page}: {link}"
                );
                let (file, _) = link.split_once('#').unwrap_or((link, ""));
                let target = if file.is_empty() {
                    out.join(page)
                } else {
                    folder.join(file)
                };
                assert!(target.is_file(), "{page}: {link}");
                pictures += usize::from(link.ends_with(".jpg"));
            }
        }
    }
    // Each picture on its book's page, and the covers on the home page.
    assert_eq!(pictures, 27 + 26 + 2);

    // Small enough for a phone, and for a public repository.
    let mut total = 0;
    for book in ["oz-chapter-1", "chair-for-the-dragon"] {
        for entry in fs::read_dir(examples.join(book)).unwrap() {
            let size = entry.unwrap().metadata().unwrap().len();
            assert!(size < 200_000);
            total += size;
        }
    }
    assert!(total < 10_000_000);
}
