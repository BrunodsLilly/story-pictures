//! The `story` command. Reads arguments, calls driving ports, prints results.

mod story_file;
#[cfg(test)]
mod tests;

use std::{
    env,
    error::Error,
    fs,
    io::{self, BufRead, Write},
    path::PathBuf,
    process::ExitCode,
    sync::Arc,
};

use bootstrap::{App, Config, PainterChoice};
use clap::{Parser, Subcommand, ValueEnum};
use domain::{Cost, Slug};
use ports::{driven::KeyStore, driving::Selection};

#[derive(Parser)]
#[command(
    name = "story",
    about = "Turns a story into a printable picture booklet"
)]
struct Args {
    /// Folder for stories and pictures
    #[arg(long, env = "STORY_HOME", global = true)]
    home: Option<PathBuf>,
    /// Who draws. Pretend and real pictures are kept in separate libraries, so
    /// give the same painter to every command for a story
    #[arg(long, value_enum, default_value_t, global = true)]
    painter: PainterName,
    #[command(subcommand)]
    command: Command,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, ValueEnum)]
enum PainterName {
    /// Free placeholder cards
    #[default]
    Pretend,
    /// Google's Nano Banana 3, paid for with your API key
    Gemini,
}

impl PainterName {
    fn choice(self) -> PainterChoice {
        match self {
            Self::Pretend => PainterChoice::Pretend,
            Self::Gemini => PainterChoice::Gemini,
        }
    }

    /// What to add to a suggested command so that it finds the same library.
    fn option(self) -> &'static str {
        match self {
            Self::Pretend => "",
            Self::Gemini => " --painter gemini",
        }
    }
}

#[derive(Subcommand)]
enum KeyCommand {
    /// Ask for the Gemini API key, without showing it, and store it in the Keychain
    Set,
}

#[derive(Subcommand)]
enum Command {
    /// Manage the API key that pays for real pictures
    Key {
        #[command(subcommand)]
        command: KeyCommand,
    },
    /// Load a story and one session from a hand-written file
    Import { file: PathBuf },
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
        /// Draw only this scene, again if needed
        #[arg(long)]
        scene: Option<u32>,
        /// Do not ask before spending money
        #[arg(long)]
        yes: bool,
    },
    /// Go back to an earlier attempt at a scene
    Choose {
        story: String,
        session: u32,
        scene: u32,
        attempt: u32,
    },
    /// Make the printable booklet
    Book {
        story: String,
        session: u32,
        /// Where to save it (default: <story>-<session>.html here)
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
    keys: Arc<dyn KeyStore>,
    gemini_url: Option<String>,
}

fn main() -> ExitCode {
    let mut surroundings = Surroundings {
        out: &mut io::stdout(),
        input: &mut io::stdin().lock(),
        ask_secret: &|prompt| rpassword::prompt_password(prompt),
        keys: bootstrap::keychain(),
        gemini_url: None,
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
    let home = match args.home {
        Some(home) => home,
        None => env::home_dir()
            .ok_or("cannot find your home folder; pass --home")?
            .join("Library/Application Support/story-pictures"),
    };
    let painter = args.painter;
    let app = bootstrap::start(Config {
        home,
        painter: painter.choice(),
        keys: around.keys.clone(),
        gemini_url: around.gemini_url.clone(),
    })?;
    match args.command {
        Command::Key {
            command: KeyCommand::Set,
        } => {
            app.key
                .keep(&(around.ask_secret)("Gemini API key (it will not show): ")?)?;
            writeln!(around.out, "Stored in the Keychain.")?;
        }
        Command::Import { file } => {
            let draft = story_file::read(&file)?;
            let (story, scenes) = (draft.story.slug.clone(), draft.session.scenes.len());
            let waiting = app.import.import(draft)?;
            writeln!(around.out, "Imported {story}: {scenes} scenes.")?;
            if !waiting.is_empty() {
                let names: Vec<_> = waiting.iter().map(Slug::as_str).collect();
                writeln!(around.out, "Look at the new sheets, then run:")?;
                writeln!(
                    around.out,
                    "  story approve {story} {}{}",
                    names.join(" "),
                    painter.option()
                )?;
            }
        }
        Command::Approve { story, subjects } => {
            let story = Slug::parse(&story)?;
            for subject in subjects {
                app.sheets.approve(&story, &Slug::parse(&subject)?)?;
                writeln!(around.out, "Approved {subject}.")?;
            }
        }
        Command::Draw {
            story,
            session,
            scene,
            yes,
        } => {
            let story = Slug::parse(&story)?;
            draw(&app, around, painter, &story, session, scene, yes)?;
        }
        Command::Choose {
            story,
            session,
            scene,
            attempt,
        } => {
            app.scenes
                .choose(&Slug::parse(&story)?, session, scene, attempt)?;
            writeln!(around.out, "Scene {scene} now uses attempt {attempt}.")?;
        }
        Command::Book {
            story,
            session,
            out,
        } => {
            let booklet = app.booklet.make(&Slug::parse(&story)?, session)?;
            let out = out.unwrap_or_else(|| format!("{story}-{session}.html").into());
            fs::write(&out, &booklet.document).map_err(|e| format!("{}: {e}", out.display()))?;
            warn_outdated(&booklet.outdated);
            writeln!(
                around.out,
                "{} pictures in {}",
                booklet.pages,
                out.display()
            )?;
            writeln!(around.out, "Open it in a browser and print, landscape.")?;
        }
    }
    Ok(())
}

fn draw(
    app: &App,
    around: &mut Surroundings<'_>,
    painter: PainterName,
    story: &Slug,
    session: u32,
    scene: Option<u32>,
    yes: bool,
) -> Result<(), Box<dyn Error>> {
    let selection = scene.map_or(Selection::Missing, Selection::Scene);
    let plan = app.scenes.plan(story, session, selection)?;
    warn_outdated(&plan.outdated);
    if plan.scenes.is_empty() {
        writeln!(around.out, "Every scene already has a picture.")?;
        return Ok(());
    }
    let total = plan.scenes.len();
    let note = match painter {
        PainterName::Pretend => " (Pretend pictures.)",
        PainterName::Gemini => "",
    };
    writeln!(around.out, "{total} to draw, about {}.{note}", plan.cost)?;
    if !yes && plan.cost > Cost::ZERO && !confirm(around)? {
        writeln!(around.out, "Nothing drawn.")?;
        return Ok(());
    }
    for (done, number) in (1..).zip(plan.scenes) {
        let attempt = app.scenes.draw(story, session, number)?;
        let cost = match attempt.cost {
            Cost::ZERO => String::new(),
            cost => format!(", {cost}"),
        };
        writeln!(
            around.out,
            "[{done}/{total}] scene {number}, attempt {}{cost}: {}",
            attempt.number,
            app.pictures.join(attempt.file.as_str()).display()
        )?;
    }
    Ok(())
}

fn warn_outdated(scenes: &[u32]) {
    for scene in scenes {
        eprintln!(
            "Note: scene {scene} changed after it was drawn. Redo it with: draw ... --scene {scene}"
        );
    }
}

fn confirm(around: &mut Surroundings<'_>) -> io::Result<bool> {
    write!(around.out, "Go ahead? [y/N] ")?;
    around.out.flush()?;
    let mut answer = String::new();
    around.input.read_line(&mut answer)?;
    Ok(matches!(answer.trim(), "y" | "Y" | "yes"))
}
