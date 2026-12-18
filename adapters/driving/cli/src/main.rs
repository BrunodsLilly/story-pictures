//! The `story` command. Reads arguments, calls driving ports, prints results.

mod make;
mod story_file;
#[cfg(test)]
mod tests;
mod who;

use std::{
    collections::HashMap,
    env,
    error::Error,
    fmt::Display,
    fs,
    io::{self, BufRead, Write},
    path::{Path, PathBuf},
    process::{self, ExitCode},
    sync::Arc,
};

use bootstrap::{App, Choice, Chosen, Config, Paid, PainterChoice, Settings, ThinkerChoice};
use clap::{Parser, Subcommand};
use domain::{Attempt, Cost, SceneName, SceneRef, Slug};
use ports::{
    driven::KeyStore,
    driving::{
        AppError, BookletOrder, Edition, FinishedBooklet, Imported, SceneState, Selection,
        SessionState, SheetSelection,
    },
};
use who::{Draws, Typed};

#[derive(Parser)]
#[command(
    name = "story",
    about = "Turns a story into a printable picture booklet"
)]
struct Args {
    /// Folder for stories and pictures
    #[arg(long, env = "STORY_HOME", global = true)]
    home: Option<PathBuf>,
    /// Who draws in this command, whoever is saved. Only `make`, `draw` and `sheets` need it,
    /// except that pretend pictures have their own library: to work there, give
    /// `--painter pretend` to every command, or save it with `story settings`
    #[arg(long, value_parser = who::choice::<PainterChoice>(), global = true)]
    painter: Option<Typed<PainterChoice>>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum KeyCommand {
    /// Ask for an API key, without showing it, and store it in the Keychain
    Set {
        /// Whose key it is
        #[arg(value_parser = who::key_owner(), default_value = "gemini")]
        provider: Paid,
    },
}

#[derive(Subcommand)]
enum Command {
    /// Manage the API keys that pay for real work
    Key {
        #[command(subcommand)]
        command: KeyCommand,
    },
    /// Show who thinks and who draws when a command does not say, or save another choice
    /// with `--thinker` and `--painter`
    Settings {
        /// Who reads a text and plans the pictures
        #[arg(long, value_parser = who::choice::<ThinkerChoice>())]
        thinker: Option<Typed<ThinkerChoice>>,
    },
    /// Make a picture book from a plain text, or go on with one: a language model
    /// plans it, and you say yes to each price and each sheet
    Make(make::Make),
    /// Load a story and one session from a hand-written file. Pictures stay with
    /// their scenes when scenes are added, moved or taken out
    Import { file: PathBuf },
    /// Show which number and id each scene has, and the state of its picture
    Scenes { story: String, session: u32 },
    /// Draw a reference sheet for everyone and everything that has none yet, from
    /// their descriptions
    Sheets {
        story: String,
        /// Draw only these, again if they already have one
        subjects: Vec<String>,
        /// Do not ask before spending money
        #[arg(long)]
        yes: bool,
    },
    /// Approve reference sheets after looking at them
    Approve {
        story: String,
        #[arg(required = true)]
        subjects: Vec<String>,
    },
    /// Draw the scenes that have no picture yet
    Draw {
        story: String,
        session: u32,
        /// Draw only this scene, again if needed: its number or its id
        #[arg(long)]
        scene: Option<SceneRef>,
        /// Do not ask before spending money
        #[arg(long)]
        yes: bool,
    },
    /// Show what to paste and attach in another app, to make the missing pictures there
    Prompts {
        story: String,
        session: u32,
        /// Show only this scene, even if it has a picture: its number or its id
        #[arg(long)]
        scene: Option<SceneRef>,
    },
    /// Use a picture made in another app for a scene. The file is copied
    Use {
        story: String,
        session: u32,
        /// Its number or its id
        scene: SceneRef,
        /// A PNG, JPEG or WebP
        file: PathBuf,
    },
    /// Go back to an earlier attempt at a scene
    Choose {
        story: String,
        session: u32,
        /// Its number or its id
        scene: SceneRef,
        attempt: u32,
    },
    /// Make the public web site about the app, with the example books, from
    /// the words and pictures in a folder. Opens no library
    Site {
        /// Where `site.toml` and the books are
        #[arg(long, default_value = "examples")]
        examples: PathBuf,
        /// The folder to write it to. Files of the same name are replaced; no other
        /// file is touched
        #[arg(long, default_value = "dist")]
        out: PathBuf,
    },
    /// Make the booklet twice: to print, and to read on a phone or computer
    Book {
        story: String,
        session: u32,
        /// Leave out the words, even for scenes that have them
        #[arg(long)]
        pictures_only: bool,
        /// Where to save the one to print (default: <story>-<session>.html here).
        /// The one for a screen goes beside it, with `-screen` in its name
        #[arg(long)]
        out: Option<PathBuf>,
    },
}

/// What the command reaches outside itself. Tests bring their own.
struct Surroundings<'a> {
    out: &'a mut dyn Write,
    input: &'a mut dyn BufRead,
    /// Asks for a line without showing what is typed.
    ask_secret: &'a dyn Fn(&str) -> io::Result<String>,
    /// Shows a picture to the user.
    open: &'a dyn Fn(&Path) -> io::Result<()>,
    keys: Arc<dyn KeyStore>,
    /// See [`Config::elsewhere`].
    elsewhere: HashMap<Paid, String>,
}

fn main() -> ExitCode {
    let mut surroundings = Surroundings {
        out: &mut io::stdout(),
        input: &mut io::stdin().lock(),
        ask_secret: &|prompt| rpassword::prompt_password(prompt),
        open: &|picture| {
            process::Command::new("open")
                .arg(picture)
                .status()
                .map(|_| ())
        },
        keys: bootstrap::keychain(),
        elsewhere: HashMap::new(),
    };
    match run(Args::parse(), &mut surroundings) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("story: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: Args, around: &mut Surroundings<'_>) -> Result<(), Box<dyn Error>> {
    // Needs no library, no home folder and nobody to work.
    if let Command::Site { examples, out } = &args.command {
        return write_site(around, examples, out);
    }
    let home = match args.home {
        Some(home) => home,
        None => env::home_dir()
            .ok_or("cannot find your home folder; pass --home")?
            .join("Library/Application Support/story-pictures"),
    };
    // Paths are shown to the user, who may be in another folder by then.
    let home = std::path::absolute(home)?;
    let settings = Settings::of(&home);
    let saved = match &args.command {
        Command::Settings { thinker } => {
            return who::settings(&settings, around, args.painter, *thinker);
        }
        // Has nothing to do with who works.
        Command::Key { .. } => Chosen::default(),
        _ => settings.load()?,
    };
    let draws = Draws::new(args.painter, saved.painter);
    if let Some(warning) = draws.warning() {
        eprintln!("{warning}");
    }
    let app = bootstrap::start(Config {
        home,
        chosen: Chosen {
            painter: draws.painter,
            thinker: match &args.command {
                Command::Make(order) => who::thinks(order.thinker, saved.thinker),
                _ => None,
            },
        },
        keys: around.keys.clone(),
        elsewhere: around.elsewhere.clone(),
    })?;
    match args.command {
        // Done above, before there was an app.
        Command::Settings { .. } | Command::Site { .. } => {}
        Command::Key {
            command: KeyCommand::Set { provider },
        } => {
            let name = provider.called();
            let key = (around.ask_secret)(&format!("{name} API key (it will not show): "))?;
            app.person.key.keep(&provider.provider(), &key)?;
            writeln!(around.out, "Stored in the Keychain.")?;
        }
        Command::Make(order) => make::make(&app, around, draws, saved.thinker, order)?,
        Command::Import { file } => {
            let draft = story_file::read(&file)?;
            let (story, session) = (draft.story.slug.clone(), draft.session);
            let imported = app.import.import(draft)?;
            show_import(around, draws, &story, session, &imported)?;
        }
        Command::Scenes { story, session } => {
            let state = app.scenes.scenes(&Slug::parse(&story)?, session)?;
            show_scenes(around, session, &state)?;
        }
        Command::Sheets {
            story,
            subjects,
            yes,
        } => {
            let subjects = subjects.iter().map(|s| Slug::parse(s));
            let subjects = subjects.collect::<Result<Vec<_>, _>>()?;
            draw_sheets(&app, around, draws, &Slug::parse(&story)?, subjects, yes)?;
        }
        Command::Approve { story, subjects } => {
            let story = Slug::parse(&story)?;
            for subject in subjects {
                let subject = Slug::parse(&subject)?;
                let seen = app.sheets.sheet(&story, &subject)?.file;
                app.person.sheets.approve(&story, &subject, &seen)?;
                let path = app.pictures.join(seen.as_str());
                writeln!(around.out, "Approved {subject}: {}", path.display())?;
            }
        }
        Command::Draw {
            story,
            session,
            scene,
            yes,
        } => {
            let story = Slug::parse(&story)?;
            draw(&app, around, draws, &story, session, scene, yes)?;
        }
        Command::Prompts {
            story,
            session,
            scene,
        } => show_prompts(&app, around, draws, &Slug::parse(&story)?, session, scene)?,
        Command::Use {
            story,
            session,
            scene,
            file,
        } => {
            let story = Slug::parse(&story)?;
            let named = |e: &dyn Display| format!("{}: {e}", file.display());
            let bytes = fs::read(&file).map_err(|e| named(&e))?;
            let new = match app.by_hand.accept(&story, session, &scene, bytes) {
                Err(e @ AppError::NotAPicture) => return Err(named(&e).into()),
                other => other?,
            };
            writeln!(
                around.out,
                "Now {} uses attempt {}, made by hand: {}",
                new.scene,
                new.attempt.number,
                app.pictures.join(new.attempt.file.as_str()).display()
            )?;
        }
        Command::Choose {
            story,
            session,
            scene,
            attempt,
        } => {
            let scene = app
                .draw
                .choose(&Slug::parse(&story)?, session, &scene, attempt)?;
            writeln!(around.out, "Now {scene} uses attempt {attempt}.")?;
        }
        Command::Book {
            story,
            session,
            pictures_only,
            out,
        } => {
            let story = Slug::parse(&story)?;
            let (print, screen) = booklet_paths(out, &story, session);
            let make = |edition| {
                let words = !pictures_only;
                app.booklet
                    .make(&story, session, BookletOrder { edition, words })
            };
            // Both are made before either is saved, so they always belong together.
            let (to_print, to_read) = (make(Edition::Print)?, make(Edition::Screen)?);
            warn_outdated(&to_print.outdated, draws, &story, session);
            save_booklets(around, [(&print, &to_print), (&screen, &to_read)])?;
        }
    }
    Ok(())
}

fn write_site(
    around: &mut Surroundings<'_>,
    examples: &Path,
    out: &Path,
) -> Result<(), Box<dyn Error>> {
    // Made in full before anything is written.
    let files = bootstrap::site(examples.to_owned()).site()?;
    for file in &files {
        let path = out.join(&file.path);
        let named = |e: io::Error| format!("{}: {e}", path.display());
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder).map_err(named)?;
        }
        fs::write(&path, &file.bytes).map_err(named)?;
    }
    let home = out.join("index.html");
    writeln!(
        around.out,
        "Wrote {} files. Open {}",
        files.len(),
        home.display()
    )?;
    Ok(())
}

/// Where the booklets go: the one to print, and the one for a screen.
fn booklet_paths(out: Option<PathBuf>, story: &Slug, session: u32) -> (PathBuf, PathBuf) {
    let print = out.unwrap_or_else(|| format!("{story}-{session}.html").into());
    let name = print.file_stem().unwrap_or_default().to_string_lossy();
    let screen = print.with_file_name(format!("{name}-screen.html"));
    (print, screen)
}

/// The one to print first.
fn save_booklets(
    around: &mut Surroundings<'_>,
    booklets: [(&PathBuf, &FinishedBooklet); 2],
) -> Result<(), Box<dyn Error>> {
    writeln!(around.out, "{} pictures.", booklets[0].1.pages)?;
    let what = ["To print, landscape", "To read on a screen"];
    for (what, (file, booklet)) in what.iter().zip(booklets) {
        fs::write(file, &booklet.document).map_err(|e| format!("{}: {e}", file.display()))?;
        let size = booklet.document.len().div_ceil(1_000_000);
        writeln!(around.out, "{what}: {} ({size} MB)", file.display())?;
    }
    Ok(())
}

fn show_import(
    around: &mut Surroundings<'_>,
    draws: Draws,
    story: &Slug,
    session: u32,
    imported: &Imported,
) -> io::Result<()> {
    let option = draws.library_option();
    let scenes = imported.scenes.len();
    writeln!(around.out, "Imported {story}: {scenes} scenes.")?;
    // Of a new session every scene is new, which goes without saying.
    if imported.added.len() < scenes {
        for scene in &imported.added {
            writeln!(around.out, "New: {scene}.")?;
        }
    }
    for id in &imported.removed {
        writeln!(
            around.out,
            "No longer in the story: {id}. Its pictures are kept, and come back with it."
        )?;
    }
    writeln!(
        around.out,
        "Scenes are numbered in order. To see them:\n  story scenes {story} {session}{option}"
    )?;
    if !imported.unapproved.is_empty() {
        let names: Vec<_> = imported.unapproved.iter().map(Slug::as_str).collect();
        let names = names.join(" ");
        writeln!(
            around.out,
            "Look at the new sheets, then run:\n  story approve {story} {names}{option}"
        )?;
    }
    Ok(())
}

fn show_scenes(
    around: &mut Surroundings<'_>,
    session: u32,
    state: &SessionState,
) -> io::Result<()> {
    writeln!(around.out, "{}, session {session}\n", state.title)?;
    let ids = state.scenes.iter().map(|s| s.scene.id.as_str().len());
    let wide = ids.max().unwrap_or_default();
    for item in &state.scenes {
        let scene = &item.scene;
        writeln!(
            around.out,
            "{:>3}  {:wide$}  {:13}  {}",
            scene.number,
            scene.id.as_str(),
            picture_state(item),
            beginning(&scene.moment),
        )?;
    }
    if !state.removed.is_empty() {
        writeln!(around.out, "\nNo longer in the story, pictures kept:")?;
    }
    for scene in &state.removed {
        let moment = beginning(&scene.moment);
        writeln!(around.out, "     {:wide$}  {moment}", scene.id.as_str())?;
    }
    Ok(())
}

fn picture_state(item: &SceneState) -> String {
    let chosen: Option<&Attempt> = item.attempts.iter().find(|a| a.chosen);
    match chosen {
        None => "no picture".to_owned(),
        Some(_) if item.outdated => "words changed".to_owned(),
        Some(attempt) => format!("attempt {}/{}", attempt.number, item.attempts.len()),
    }
}

/// Enough of a text to know it by, on one line.
fn beginning(text: &str) -> String {
    const LETTERS: usize = 60;
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.char_indices().nth(LETTERS) {
        Some((end, _)) => format!("{}…", line[..end].trim_end()),
        None => line,
    }
}

fn draw(
    app: &App,
    around: &mut Surroundings<'_>,
    draws: Draws,
    story: &Slug,
    session: u32,
    scene: Option<SceneRef>,
    yes: bool,
) -> Result<(), Box<dyn Error>> {
    if yes {
        draws.allow_yes()?;
    }
    let selection = scene.map_or(Selection::Missing, Selection::Scene);
    let plan = match app.draw.plan(story, session, selection) {
        Err(AppError::NoPainter) => return Err(who_draws(draws, story, session).into()),
        other => other?,
    };
    warn_outdated(&plan.outdated, draws, story, session);
    if plan.scenes.is_empty() {
        writeln!(around.out, "Every scene already has a picture.")?;
        return Ok(());
    }
    let total = plan.scenes.len();
    let note = draws.note();
    writeln!(around.out, "{total} to draw, about {}.{note}", plan.cost)?;
    if !yes && plan.cost > Cost::ZERO && !confirm(around)? {
        writeln!(around.out, "Nothing drawn.")?;
        return Ok(());
    }
    app.person.cost.accept_cost(&plan.quote, plan.cost)?;
    for (done, scene) in (1..).zip(plan.scenes) {
        let new = app.draw.draw(&plan.quote, &scene.id)?;
        let attempt = new.attempt;
        let cost = paid(attempt.cost);
        writeln!(
            around.out,
            "[{done}/{total}] {}, attempt {}{cost}: {}",
            new.scene,
            attempt.number,
            app.pictures.join(attempt.file.as_str()).display()
        )?;
    }
    Ok(())
}

fn draw_sheets(
    app: &App,
    around: &mut Surroundings<'_>,
    draws: Draws,
    story: &Slug,
    subjects: Vec<Slug>,
    yes: bool,
) -> Result<(), Box<dyn Error>> {
    if yes {
        draws.allow_yes()?;
    }
    let selection = if subjects.is_empty() {
        SheetSelection::Missing
    } else {
        SheetSelection::These(subjects)
    };
    let plan = match app.draw_sheets.plan(story, selection) {
        Err(AppError::NoPainter) => return Err(who::painters().into()),
        other => other?,
    };
    if plan.subjects.is_empty() {
        writeln!(around.out, "Everyone and everything already has a sheet.")?;
        return Ok(());
    }
    let names: Vec<_> = plan.subjects.iter().map(|s| s.slug.as_str()).collect();
    let names = names.join(" ");
    let total = plan.subjects.len();
    let note = draws.note();
    writeln!(
        around.out,
        "{total} to draw, about {}: {names}.{note}",
        plan.cost
    )?;
    if !yes && plan.cost > Cost::ZERO && !confirm(around)? {
        writeln!(around.out, "Nothing drawn.")?;
        return Ok(());
    }
    app.person.cost.accept_cost(&plan.quote, plan.cost)?;
    for (done, subject) in (1..).zip(&plan.subjects) {
        let new = app.draw_sheets.draw(&plan.quote, &subject.slug)?;
        writeln!(
            around.out,
            "[{done}/{total}] {}{}: {}",
            subject.slug,
            paid(new.cost),
            app.pictures.join(new.sheet.file.as_str()).display()
        )?;
    }
    let option = draws.library_option();
    writeln!(
        around.out,
        "Look at them, then run:\n  story approve {story} {names}{option}"
    )?;
    Ok(())
}

/// What a finished picture cost, if anything.
fn paid(cost: Cost) -> String {
    match cost {
        Cost::ZERO => String::new(),
        cost => format!(", {cost}"),
    }
}

fn who_draws(draws: Draws, story: &Slug, session: u32) -> String {
    format!(
        "{}\n\
         Or make the pictures yourself in another app:\n  \
         story prompts {story} {session}{option}\n  \
         story use {story} {session} SCENE FILE{option}",
        who::painters(),
        option = draws.library_option()
    )
}

/// Paths and prompts stand at the start of their own lines, so they copy cleanly.
/// The last command names the scene by its id, which still holds if scenes move
/// while the picture is being made.
fn show_prompts(
    app: &App,
    around: &mut Surroundings<'_>,
    draws: Draws,
    story: &Slug,
    session: u32,
    scene: Option<SceneRef>,
) -> Result<(), Box<dyn Error>> {
    let option = draws.library_option();
    let selection = scene.map_or(Selection::Missing, Selection::Scene);
    let plan = app.by_hand.prompts(story, session, selection)?;
    warn_outdated(&plan.outdated, draws, story, session);
    if plan.scenes.is_empty() {
        writeln!(
            around.out,
            "Every scene already has a picture. Make the booklet with:\n  \
             story book {story} {session}{option}"
        )?;
    }
    for todo in plan.scenes {
        let SceneName { number, id } = todo.scene;
        writeln!(around.out, "===== Scene {number}: {id} =====\n")?;
        if !todo.sheets.is_empty() {
            writeln!(around.out, "Attach these sheets, in this order:\n")?;
            for sheet in &todo.sheets {
                let path = app.pictures.join(sheet.as_str());
                writeln!(around.out, "{}", path.display())?;
            }
            writeln!(around.out)?;
        }
        writeln!(
            around.out,
            "Ask for a wide picture (16:9) if the app has that setting, and paste:\n\n\
             {}\n\
             Save the picture, then run this with its file name:\n  \
             story use {story} {session} {id} FILE{option}\n",
            todo.prompt
        )?;
    }
    Ok(())
}

fn warn_outdated(scenes: &[SceneName], draws: Draws, story: &Slug, session: u32) {
    let (command, option) = match draws.painter {
        None => ("prompts", draws.library_option()),
        Some(_) => ("draw", draws.option()),
    };
    for scene in scenes {
        eprintln!(
            "Note: {scene} changed after its picture was made. Make it again with:\n  \
             story {command} {story} {session} --scene {}{option}",
            scene.number
        );
    }
}

fn confirm(around: &mut Surroundings<'_>) -> io::Result<bool> {
    let answer = read_answer(around, "Go ahead? [y/N]")?;
    Ok(matches!(answer.as_str(), "y" | "Y" | "yes"))
}

/// Empty if the person only pressed Return, or there is nobody to ask.
fn read_answer(around: &mut Surroundings<'_>, question: &str) -> io::Result<String> {
    write!(around.out, "{question} ")?;
    around.out.flush()?;
    let mut answer = String::new();
    around.input.read_line(&mut answer)?;
    Ok(answer.trim().to_owned())
}
