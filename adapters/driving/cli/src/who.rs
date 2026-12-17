//! Who draws and who thinks: naming them, saving a choice and showing it.

use std::{error::Error, io};

use bootstrap::{Choice, Chosen, Paid, PainterChoice, Settings, ThinkerChoice};
use clap::builder::{PossibleValue, PossibleValuesParser, TypedValueParser};

use crate::Surroundings;

const NONE: &str = "none";

/// What was typed for a choice: a name, or `none`.
#[derive(Debug, Clone, Copy)]
pub struct Typed<T>(Option<T>);

pub fn choice<T: Choice + Send + Sync>() -> impl TypedValueParser<Value = Typed<T>> {
    let nobody = PossibleValue::new(NONE).help("Nobody, even if one is saved");
    let names = T::ALL
        .iter()
        .map(|c| PossibleValue::new(c.name()).help(about(*c)));
    PossibleValuesParser::new(names.chain([nobody])).map(|name| Typed(T::find(&name)))
}

pub fn key_owner() -> impl TypedValueParser<Value = Paid> {
    PossibleValuesParser::new(Paid::ALL.iter().map(|c| c.name()))
        .map(|name| Paid::find(&name).expect("one of the names"))
}

fn about<T: Choice>(choice: T) -> String {
    match choice.paid() {
        Some(_) => format!("{}, paid for with your API key", choice.called()),
        None => format!("{}, free, for trying things out", choice.called()),
    }
}

fn list<T: Choice>(option: &str) -> String {
    let line = |c: &T| format!("  --{option} {:9}  {}\n", c.name(), about(*c));
    T::ALL.iter().map(line).collect()
}

/// For a command that needs a painter and has none.
pub fn painters() -> String {
    format!(
        "say who draws:\n{}Or save one for every time: story settings --painter NAME",
        list::<PainterChoice>("painter")
    )
}

pub fn painters_and_thinkers() -> String {
    format!(
        "say who thinks and who draws:\n{}{}\
         Or save them for every time: story settings --thinker NAME --painter NAME\n\
         Nothing is spent before you say yes to a price or a limit",
        list::<ThinkerChoice>("thinker"),
        list::<PainterChoice>("painter")
    )
}

/// Who draws in this command, and who does when the command names nobody.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Draws {
    pub painter: Option<PainterChoice>,
    saved: Option<PainterChoice>,
    named: bool,
}

impl Draws {
    pub fn new(typed: Option<Typed<PainterChoice>>, saved: Option<PainterChoice>) -> Self {
        Self {
            painter: typed.map_or(saved, |t| t.0),
            saved,
            named: typed.is_some(),
        }
    }

    /// The option that names this painter.
    pub fn option(self) -> String {
        let name = self.painter.map_or(NONE, Choice::name);
        format!(" --painter {name}")
    }

    /// What to add to a suggested command so that it finds the same library.
    /// Pretend pictures are always named, also in case the choice changes.
    pub fn library_option(self) -> String {
        let pretend = Some(PainterChoice::Pretend);
        if self.painter == pretend || self.saved == pretend {
            self.option()
        } else {
            String::new()
        }
    }

    /// For the pretend library when the command did not ask for it.
    pub fn warning(self) -> Option<&'static str> {
        let unasked = !self.named && self.painter == Some(PainterChoice::Pretend);
        unasked.then_some(
            "Note: this is the library of pretend pictures, because your saved painter is \
             pretend. For the real one, add --painter none or another painter.",
        )
    }

    /// Beside a price, so that nobody pays without knowing whom.
    pub fn note(self) -> String {
        match self.painter {
            None => String::new(),
            Some(PainterChoice::Pretend) => " (Pretend pictures.)".to_owned(),
            Some(painter) => format!(" (By {}.)", painter.called()),
        }
    }

    /// `--yes` skips the question that would show who is paid.
    pub fn allow_yes(self) -> Result<(), String> {
        let paid = self.painter.filter(|p| p.paid().is_some());
        match paid {
            Some(painter) if !self.named => Err(format!(
                "--yes spends without asking, so name who is paid too: --yes{} for {}. Nothing \
                 was sent",
                self.option(),
                painter.called()
            )),
            _ => Ok(()),
        }
    }
}

/// Who thinks in this command.
pub fn thinks(
    typed: Option<Typed<ThinkerChoice>>,
    saved: Option<ThinkerChoice>,
) -> Option<ThinkerChoice> {
    typed.map_or(saved, |t| t.0)
}

/// Saves what was typed, if anything, and shows what is saved then.
pub fn settings(
    settings: &Settings,
    around: &mut Surroundings<'_>,
    painter: Option<Typed<PainterChoice>>,
    thinker: Option<Typed<ThinkerChoice>>,
) -> Result<(), Box<dyn Error>> {
    let mut chosen = settings.load()?;
    let change = painter.is_some() || thinker.is_some();
    if change {
        chosen = Chosen {
            painter: painter.map_or(chosen.painter, |t| t.0),
            thinker: thinks(thinker, chosen.thinker),
        };
        settings.save(chosen)?;
        writeln!(around.out, "Saved.")?;
    }
    show(around, chosen)?;
    Ok(())
}

fn show(around: &mut Surroundings<'_>, chosen: Chosen) -> io::Result<()> {
    let out = &mut around.out;
    writeln!(out, "Thinker: {}", saved(chosen.thinker))?;
    writeln!(out, "Painter: {}", saved(chosen.painter))?;
    if chosen.painter == Some(PainterChoice::Pretend) {
        writeln!(
            out,
            "Every command now uses the library of pretend pictures, unless it names another \
             painter or --painter none."
        )?;
    }
    let mut paid: Vec<Paid> = Vec::new();
    paid.extend(chosen.thinker.and_then(Choice::paid));
    paid.extend(chosen.painter.and_then(Choice::paid));
    paid.dedup();
    if !paid.is_empty() {
        writeln!(out, "If a key is not stored yet:")?;
    }
    for paid in &paid {
        writeln!(out, "  story key set {}", paid.name())?;
    }
    if chosen.painter.is_none() || chosen.thinker.is_none() {
        writeln!(out, "To choose:")?;
        write!(out, "{}", list::<ThinkerChoice>("thinker"))?;
        write!(out, "{}", list::<PainterChoice>("painter"))?;
        writeln!(
            out,
            "  as in: story settings --thinker gemini --painter gemini"
        )?;
    }
    Ok(())
}

fn saved<T: Choice>(choice: Option<T>) -> String {
    match choice {
        Some(choice) => format!("{} ({})", choice.name(), about(choice)),
        None => "nobody saved, so name one each time".to_owned(),
    }
}
