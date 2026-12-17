//! `story make`: shows each step of the agent and passes on what the person
//! answers.

use std::{error::Error, fs, io, path::PathBuf};

use bootstrap::{App, Choice, ThinkerChoice};
use clap::{
    Args,
    builder::{PossibleValuesParser, TypedValueParser},
};
use domain::{Audience, Cost, Slug, SubjectKind};
use ports::driving::{
    AppError, BookOrder, BookPlan, BookText, Drawings, Price, RunId, Step, ThinkingAsk,
    ThinkingLimit,
};

use crate::{
    Surroundings, booklet_paths, paid, read_answer, save_booklets, warn_outdated,
    who::{self, Draws, Typed},
};

#[derive(Args)]
pub struct Make {
    /// The text, as plain text. Its words are printed exactly as they are
    file: PathBuf,
    /// Who reads the text and plans the pictures
    #[arg(long, value_parser = who::choice::<ThinkerChoice>())]
    pub thinker: Option<Typed<ThinkerChoice>>,
    /// Whom the book is for. A toddler, about one and a half, gets a few words and one big,
    /// simple picture on each page. A book that is planned keeps this, and so does its next
    /// session [default: child]
    #[arg(long = "for", value_name = "WHO", value_parser = audience())]
    audience: Option<Audience>,
    /// About how many words go with each picture [default: 40, or 8 for a toddler]
    #[arg(long)]
    words: Option<u32>,
    /// The story's short name (default: from the file's name)
    #[arg(long)]
    story: Option<String>,
    /// Which sitting of the story this text is
    #[arg(long, default_value_t = 1)]
    session: u32,
    /// Where to save the booklet to print (default: <story>-<session>.html here).
    /// The one for a screen goes beside it, with `-screen` in its name
    #[arg(long)]
    out: Option<PathBuf>,
}

fn audience() -> impl TypedValueParser<Value = Audience> {
    PossibleValuesParser::new(Audience::ALL.iter().map(|a| a.name()))
        .try_map(|name| Audience::parse(&name))
}

impl Make {
    fn text(&self) -> Result<BookOrder, Box<dyn Error>> {
        let named = |why: &str| format!("{}: {why}", self.file.display());
        let bytes = fs::read(&self.file).map_err(|e| named(&e.to_string()))?;
        let text = String::from_utf8(bytes)
            .map_err(|_| named("this is not plain text. Save it as plain text (UTF-8) first"))?;
        let name = match &self.story {
            Some(name) => name.clone(),
            None => short(&self.file.file_stem().unwrap_or_default().to_string_lossy()),
        };
        let story = Slug::parse(&name)
            .map_err(|e| format!("{e}. Give the story a short name with --story"))?;
        Ok(BookOrder {
            story,
            session: self.session,
            // A mark that some programs put in front. It is not a word.
            text: text.trim_start_matches('\u{feff}').to_owned(),
            audience: self.audience,
            pace: self.words,
        })
    }
}

/// Whom the book is for, unless it is the usual one. It may have been said long ago.
fn whom(app: &App, text: &BookText) -> Result<Option<String>, AppError> {
    if text.audience == Audience::default() {
        return Ok(None);
    }
    let (who, pace) = (text.audience.name(), text.pace);
    let mut line = format!("For a {who}: one picture for each short page, or about {pace} words.");
    if app.plan.book(text)?.story.is_some() {
        line.push_str(" The look that is saved stays until you ask for another.");
    }
    Ok(Some(line))
}

/// `The Fox, part 2` becomes `the-fox-part-2`.
fn short(name: &str) -> String {
    let words = name.split(|c: char| !c.is_ascii_alphanumeric());
    let words: Vec<_> = words.filter(|w| !w.is_empty()).collect();
    words.join("-").to_ascii_lowercase()
}

const STOPPED: &str = "Stopped. Everything that was made is kept. Run the same command to go on.";

const APPROVE: &str = "Approve this picture? [y, o to open it, what to change, or Return to stop]";

/// Where the next step comes from, and where to show it.
struct Talk<'a, 'b> {
    app: &'a App,
    run: RunId,
    around: &'a mut Surroundings<'b>,
    draws: Draws,
}

/// What a person typed at a stop.
#[derive(Debug, PartialEq, Eq)]
enum Answer {
    Yes,
    No,
    /// Nothing at all, or the input has ended.
    Stop,
    Words(String),
}

impl Answer {
    /// A plain yes or no must not reach the model, where it would cost money and
    /// might change the book. So its case and a final full stop do not matter.
    fn read(typed: String) -> Self {
        let word = typed.strip_suffix('.').unwrap_or(&typed).to_lowercase();
        match word.as_str() {
            "" if typed.is_empty() => Self::Stop,
            "y" | "yes" => Self::Yes,
            "n" | "no" | "nothing" => Self::No,
            _ => Self::Words(typed),
        }
    }
}

pub fn make(
    app: &App,
    around: &mut Surroundings<'_>,
    draws: Draws,
    saved: Option<ThinkerChoice>,
    order: Make,
) -> Result<(), Box<dyn Error>> {
    let thinker = who::thinks(order.thinker, saved);
    let (Some(thinker), Some(painter)) = (thinker, draws.painter) else {
        return Err(who::painters_and_thinkers().into());
    };
    let text = app.plan.text(order.text()?)?;
    let (story, session) = (text.story.clone(), text.session);
    let whom = whom(app, &text)?;
    let run = app.agent.start(text)?;
    let (print, screen) = booklet_paths(order.out, &story, session);
    let mut talk = Talk {
        app,
        run,
        around,
        draws,
    };
    talk.line(&format!(
        "Planned by {}, drawn by {}.",
        thinker.called(),
        painter.called()
    ))?;
    if let Some(whom) = whom {
        talk.line(&whom)?;
    }
    loop {
        let go_on = match app.agent.next(&talk.run)? {
            Step::Thinking => talk.line("Thinking. This can take a minute or two.")?,
            Step::Planned(plan) => talk.plan(&plan)?,
            Step::Said(words) => talk.model(&words)?,
            Step::SheetDrawn {
                name,
                new,
                done,
                total,
            } => {
                let path = app.pictures.join(new.sheet.file.as_str());
                let cost = paid(new.cost);
                talk.line(&format!(
                    "[{done}/{total}] sheet for {name}{cost}: {}",
                    path.display()
                ))?
            }
            Step::PictureDrawn { new, done, total } => {
                let path = app.pictures.join(new.attempt.file.as_str());
                let cost = paid(new.attempt.cost);
                talk.line(&format!(
                    "[{done}/{total}] {}{cost}: {}",
                    new.scene,
                    path.display()
                ))?
            }
            Step::AllowThinking(ask) => talk.allow(&ask)?,
            Step::Question(question) => {
                talk.model(&question)?;
                talk.ask_for_words("Your answer (Return alone stops):")?
            }
            Step::Price(price) => talk.price(&price)?,
            Step::LookAtSheet { subject, file } => {
                let path = app.pictures.join(file.as_str());
                talk.line(&format!(
                    "\nThe sheet for {}: {}\n  {}",
                    subject.name,
                    path.display(),
                    subject.description
                ))?;
                loop {
                    match talk.ask(APPROVE)? {
                        Answer::Words(word) if word == "o" => {
                            if let Err(e) = (talk.around.open)(&path) {
                                talk.line(&format!("It would not open: {e}"))?;
                            }
                        }
                        Answer::Yes => {
                            app.person.sheets.approve(&story, &subject.slug, &file)?;
                            break talk.line("Approved.")?;
                        }
                        other => break talk.pass_on(other)?,
                    }
                }
            }
            Step::Trouble(why) => {
                talk.line(&format!("\nIt stopped: {why}."))?;
                match talk.ask("Try again? [y, what to change, or Return to stop]")? {
                    Answer::Yes => {
                        app.agent.again(&talk.run)?;
                        true
                    }
                    other => talk.pass_on(other)?,
                }
            }
            Step::Finished(book) => {
                warn_outdated(&book.print.outdated, draws, &story, session);
                talk.line("")?;
                save_booklets(
                    talk.around,
                    [(&print, &book.print), (&screen, &book.screen)],
                )?;
                if book.thinking.spent > Cost::ZERO {
                    talk.line(&format!(
                        "Thinking cost {} in this run.",
                        book.thinking.spent
                    ))?;
                }
                if !talk.ask_for_change()? {
                    return Ok(());
                }
                true
            }
        };
        if !go_on {
            talk.line(STOPPED)?;
            return Ok(());
        }
    }
}

// Each returns whether to go on.
impl Talk<'_, '_> {
    fn line(&mut self, text: &str) -> io::Result<bool> {
        writeln!(self.around.out, "{text}")?;
        Ok(true)
    }

    /// Marks the model's words on every line, so they cannot pass for ours.
    fn model(&mut self, words: &str) -> io::Result<bool> {
        writeln!(self.around.out, "\nThe model says:")?;
        for line in words.lines() {
            writeln!(self.around.out, "  | {line}")?;
        }
        Ok(true)
    }

    fn ask(&mut self, question: &str) -> io::Result<Answer> {
        loop {
            match Answer::read(read_answer(self.around, question)?) {
                Answer::No => self.line("Then say what to change, or press Return to stop.")?,
                answer => return Ok(answer),
            };
        }
    }

    /// Once the book is finished. Returns whether there is something to change.
    fn ask_for_change(&mut self) -> Result<bool, Box<dyn Error>> {
        let mut question = "Anything to change? (Return alone finishes):";
        loop {
            match Answer::read(read_answer(self.around, question)?) {
                Answer::Yes => question = "What should change? (Return alone finishes):",
                Answer::No | Answer::Stop => return Ok(false),
                words => return Ok(self.pass_on(words)?),
            }
        }
    }

    /// For an answer that is no yes.
    fn pass_on(&mut self, answer: Answer) -> Result<bool, AppError> {
        match answer {
            Answer::Words(words) => {
                self.app.agent.say(&self.run, &words)?;
                self.app.person.changes.allow_changes(&self.run)?;
                Ok(true)
            }
            Answer::Yes | Answer::No | Answer::Stop => Ok(false),
        }
    }

    /// For a question of the model's: every answer but none goes to it, also `yes`
    /// and `no`.
    fn ask_for_words(&mut self, question: &str) -> Result<bool, Box<dyn Error>> {
        let words = read_answer(self.around, question)?;
        if words.is_empty() {
            return Ok(false);
        }
        Ok(self.pass_on(Answer::Words(words))?)
    }

    fn plan(&mut self, plan: &BookPlan) -> io::Result<bool> {
        let out = &mut self.around.out;
        let words: usize = plan.scenes.iter().map(|s| s.words).sum();
        let pictures = plan.scenes.len();
        writeln!(
            out,
            "\n{}: {pictures} pictures for {words} words",
            plan.title
        )?;
        writeln!(out, "Style: {}\n", plan.style)?;
        for subject in &plan.subjects {
            let kind = match subject.kind {
                SubjectKind::Character => "character",
                SubjectKind::Place => "place",
                SubjectKind::Thing => "thing",
            };
            writeln!(out, "  {} ({kind}): {}", subject.name, subject.description)?;
        }
        writeln!(out)?;
        for placed in &plan.scenes {
            let scene = &placed.scene;
            writeln!(
                out,
                "{:>3}  {:>3} words  {}",
                scene.number, placed.words, scene.moment
            )?;
        }
        writeln!(out)?;
        Ok(true)
    }

    fn price(&mut self, price: &Price) -> Result<bool, Box<dyn Error>> {
        let Price {
            cost,
            drawings,
            pictures,
            ..
        } = price;
        let note = self.draws.note();
        let what = match drawings {
            Drawings::Sheets(subjects) => {
                let names: Vec<_> = subjects.iter().map(|s| s.name.as_str()).collect();
                format!(
                    "Reference sheets to draw: {}. About {cost}.{note} The {pictures} pictures of \
                     the book come after them, with a price of their own.",
                    names.join(", ")
                )
            }
            Drawings::Pictures(scenes) => {
                let numbers: Vec<_> = scenes.iter().map(|s| s.number.to_string()).collect();
                format!(
                    "Pictures to draw: {} of {pictures}. About {cost}.{note}\nThese: {}.",
                    scenes.len(),
                    numbers.join(", ")
                )
            }
        };
        self.line(&what)?;
        // Nothing to pay, so nothing to ask: as in `story draw`.
        let answer = if *cost == Cost::ZERO {
            Answer::Yes
        } else {
            self.ask("Go ahead? [y, what to change, or Return to stop]")?
        };
        if let Answer::Yes = answer {
            self.app.person.cost.accept_cost(&price.quote, *cost)?;
            return Ok(true);
        }
        Ok(self.pass_on(answer)?)
    }

    fn allow(&mut self, ask: &ThinkingAsk) -> Result<bool, Box<dyn Error>> {
        let allow = |talk: &Self, limit| talk.app.person.thinking.allow(&talk.run, limit);
        match ask {
            ThinkingAsk::Money {
                model,
                spent,
                allowed,
                suggested,
            } => {
                if *suggested == Cost::ZERO {
                    allow(self, ThinkingLimit::UpTo(Cost::ZERO))?;
                    return Ok(true);
                }
                if *allowed == Cost::ZERO {
                    self.line(&format!(
                        "\n{model} reads and plans, and each answer costs money. It stops before \
                         it could pass your limit. Pictures have their own price later."
                    ))?;
                } else {
                    self.line(&format!(
                        "\n{model} has spent {spent} of {allowed}, and its next answer could \
                         pass that."
                    ))?;
                }
                let question = format!(
                    "Allow up to {suggested} in all for thinking in this run? [y, another amount, \
                     or Return to stop]"
                );
                let limit = loop {
                    match self.ask(&question)? {
                        Answer::Yes => break *suggested,
                        Answer::No | Answer::Stop => return Ok(false),
                        Answer::Words(words) => match dollars(&words) {
                            Some(amount) => break amount,
                            None => self.line("Type an amount in dollars, such as 1.50.")?,
                        },
                    };
                };
                allow(self, ThinkingLimit::UpTo(limit))?;
                Ok(self.line(&format!("Up to {limit} for thinking."))?)
            }
            ThinkingAsk::Plan { model, billed } => {
                if *billed > Cost::ZERO {
                    self.line(&format!(
                        "\n{model} was to be covered by your plan, but {billed} was charged."
                    ))?;
                }
                self.line(&format!(
                    "\n{model} reads and plans on the plan you already pay for, and uses up some \
                     of its limits."
                ))?;
                loop {
                    match self.ask("Use your plan for this run? [y, or Return to stop]")? {
                        Answer::Yes => break,
                        Answer::No | Answer::Stop => return Ok(false),
                        Answer::Words(_) => self.line("Type y, or press Return to stop.")?,
                    };
                }
                allow(self, ThinkingLimit::OnPlan)?;
                Ok(true)
            }
        }
    }
}

/// `2`, `2.5` or `$2.50`.
fn dollars(text: &str) -> Option<Cost> {
    let text = text.trim().trim_start_matches('$');
    let (whole, part) = text.split_once('.').unwrap_or((text, ""));
    let digits = |s: &str| s.chars().all(|c| c.is_ascii_digit());
    if whole.is_empty() || whole.len() > 3 || part.len() > 2 || !digits(whole) || !digits(part) {
        return None;
    }
    let whole: u64 = whole.parse().ok()?;
    let cents: u64 = format!("{part:0<2}").parse().ok()?;
    Some(Cost::micros(whole * 1_000_000 + cents * 10_000))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_amount_is_dollars_with_at_most_two_decimals() {
        for (text, micros) in [
            ("2", 2_000_000),
            ("$2.5", 2_500_000),
            ("0.75", 750_000),
            ("0", 0),
        ] {
            assert_eq!(dollars(text), Some(Cost::micros(micros)), "{text}");
        }
        for text in ["", "$", "-1", "1,50", "1.505", "1000", "two", ".5", "1e3"] {
            assert_eq!(dollars(text), None, "{text}");
        }
    }

    #[test]
    fn a_short_name_comes_from_the_file() {
        assert_eq!(short("The Fox, part 2"), "the-fox-part-2");
        assert_eq!(short("été"), "t");
        assert_eq!(short("…"), "");
    }
}
