//! The `story` command. Reads arguments, calls driving ports, prints results.

mod story_file;

use std::{
    env,
    error::Error,
    fs,
    io::{self, BufRead, Write},
    path::PathBuf,
    process::ExitCode,
};

use bootstrap::{App, Config, PainterChoice};
use clap::{Parser, Subcommand};
use domain::Slug;
use ports::driving::Selection;

#[derive(Parser)]
#[command(
    name = "story",
    about = "Turns a story into a printable picture booklet"
)]
struct Args {
    /// Folder for stories and pictures
    #[arg(long, env = "STORY_HOME", global = true)]
    home: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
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

fn main() -> ExitCode {
    match run(Args::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("story: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: Args) -> Result<(), Box<dyn Error>> {
    let home = match args.home {
        Some(home) => home,
        None => env::home_dir()
            .ok_or("cannot find your home folder; pass --home")?
            .join("Library/Application Support/story-pictures"),
    };
    let app = bootstrap::start(Config {
        home,
        painter: PainterChoice::Pretend,
    })?;
    match args.command {
        Command::Import { file } => {
            let draft = story_file::read(&file)?;
            let (story, scenes) = (draft.story.slug.clone(), draft.session.scenes.len());
            let waiting = app.import.import(draft)?;
            println!("Imported {story}: {scenes} scenes.");
            if !waiting.is_empty() {
                let names: Vec<_> = waiting.iter().map(Slug::as_str).collect();
                println!("Look at the new sheets, then run:");
                println!("  story approve {story} {}", names.join(" "));
            }
        }
        Command::Approve { story, subjects } => {
            let story = Slug::parse(&story)?;
            for subject in subjects {
                app.sheets.approve(&story, &Slug::parse(&subject)?)?;
                println!("Approved {subject}.");
            }
        }
        Command::Draw {
            story,
            session,
            scene,
            yes,
        } => draw(&app, &Slug::parse(&story)?, session, scene, yes)?,
        Command::Choose {
            story,
            session,
            scene,
            attempt,
        } => {
            app.scenes
                .choose(&Slug::parse(&story)?, session, scene, attempt)?;
            println!("Scene {scene} now uses attempt {attempt}.");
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
            println!("{} pictures in {}", booklet.pages, out.display());
            println!("Open it in a browser and print, landscape.");
        }
    }
    Ok(())
}

fn draw(
    app: &App,
    story: &Slug,
    session: u32,
    scene: Option<u32>,
    yes: bool,
) -> Result<(), Box<dyn Error>> {
    let selection = scene.map_or(Selection::Missing, Selection::Scene);
    let plan = app.scenes.plan(story, session, selection)?;
    warn_outdated(&plan.outdated);
    if plan.scenes.is_empty() {
        println!("Every scene already has a picture.");
        return Ok(());
    }
    let total = plan.scenes.len();
    println!("{total} to draw, about {}. (Pretend pictures.)", plan.cost);
    if !yes && plan.cost > domain::Cost::ZERO && !confirm()? {
        println!("Nothing drawn.");
        return Ok(());
    }
    for (done, number) in (1..).zip(plan.scenes) {
        let attempt = app.scenes.draw(story, session, number)?;
        println!(
            "[{done}/{total}] scene {number}, attempt {}: {}",
            attempt.number,
            app.pictures.join(attempt.file.as_str()).display()
        );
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

fn confirm() -> io::Result<bool> {
    print!("Go ahead? [y/N] ");
    io::stdout().flush()?;
    let mut answer = String::new();
    io::stdin().lock().read_line(&mut answer)?;
    Ok(matches!(answer.trim(), "y" | "Y" | "yes"))
}
