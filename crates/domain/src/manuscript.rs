//! An author's text, cut into numbered pieces so that someone else can say where
//! each scene starts and ends without ever writing the words.

use std::ops::Range;

use crate::{DomainError, Scene, SceneId, Slug, WrittenScene, words};

/// The most one sitting can hold, about 45 minutes of reading aloud.
pub const MOST_WORDS: usize = 6_000;

/// The pieces are numbered from 1. Put together, they are the text to the letter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manuscript {
    text: String,
    /// Where each piece ends, and so where the next one starts.
    ends: Vec<usize>,
    by_line: bool,
}

/// From one piece to another, both included.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub first: u32,
    pub last: u32,
}

/// What the author put on one page of a very short text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Page {
    pub span: Span,
    pub words: usize,
    /// It is one picture: it is short, or there is no place to cut it. Any other
    /// page is too much for one.
    pub whole: bool,
}

/// A page is short up to this many times the words wanted for one picture. The
/// author chose what goes together, so it may have far more than the pace.
const SHORT_PAGE: usize = 3;

/// A scene whose words are named by number.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedScene {
    /// See [`WrittenScene::id`].
    pub id: Option<SceneId>,
    pub span: Span,
    pub moment: String,
    /// Words from the scene's own pieces.
    pub cue: String,
    pub subjects: Vec<Slug>,
}

impl Manuscript {
    /// A piece is a sentence. In lines that start with `>` it is a line, because
    /// those keep their breaks.
    pub fn new(text: &str) -> Result<Self, DomainError> {
        Self::cut(text, false)
    }

    /// For a text that is written page by page, with a few words on each. A piece
    /// also ends where a line does, and the text has [`Manuscript::pages`]. Every
    /// place where [`Manuscript::new`] cuts is cut here too.
    pub fn by_line(text: &str) -> Result<Self, DomainError> {
        Self::cut(text, true)
    }

    fn cut(text: &str, by_line: bool) -> Result<Self, DomainError> {
        let count = count_words(text);
        if count == 0 {
            return Err(DomainError::Empty("the text".to_owned()));
        }
        if count > MOST_WORDS {
            return Err(DomainError::TextTooLong { words: count });
        }
        let mut ends = Vec::new();
        let mut start = 0;
        for cut in cuts(text, by_line).into_iter().chain([text.len()]) {
            // A piece has words. Anything else belongs to the one before it.
            if count_words(&text[start..cut]) > 0 {
                ends.push(cut);
            } else if let Some(end) = ends.last_mut() {
                *end = cut;
            } else {
                continue;
            }
            start = cut;
        }
        Ok(Self {
            text: text.to_owned(),
            ends,
            by_line,
        })
    }

    pub fn pieces(&self) -> impl Iterator<Item = &str> {
        let starts = std::iter::once(0).chain(self.ends.iter().copied());
        starts.zip(&self.ends).map(|(a, b)| &self.text[a..*b])
    }

    /// The author's pages, in order, if the text was cut by line. A blank line ends
    /// a page. Where there is none, or too much for one picture before the next, each
    /// line is a page, unless one goes on in lowercase, as in a wrapped paragraph.
    pub fn pages(&self, pace: u32) -> Vec<Page> {
        let mut pages = Vec::new();
        if !self.by_line {
            return pages;
        }
        let words = |pieces: &[&str]| pieces.iter().map(|p| count_words(p)).sum::<usize>();
        let whole =
            |pieces: &[&str]| pieces.len() == 1 || words(pieces) <= pace as usize * SHORT_PAGE;
        let pieces: Vec<&str> = self.pieces().collect();
        let blocks: Vec<_> = pieces.split_inclusive(|p| after(p).ends_page).collect();
        let mut next = 1;
        for block in &blocks {
            let lines: Vec<_> = block.split_inclusive(|p| after(p).ends_line).collect();
            // Where the first line starts in lowercase too, that says nothing.
            let small = |line: &&[&str]| {
                let first = line[0].chars().find(|c| c.is_alphanumeric());
                first.is_some_and(char::is_lowercase)
            };
            let wrapped = !small(&lines[0]) && lines.iter().any(small);
            let together = whole(block) && blocks.len() > 1;
            let parts = if together || wrapped {
                vec![*block]
            } else {
                lines
            };
            for part in parts {
                let last = next + part.len() as u32 - 1;
                pages.push(Page {
                    span: Span { first: next, last },
                    words: words(part),
                    whole: whole(part),
                });
                next = last + 1;
            }
        }
        pages
    }

    pub fn last(&self) -> u32 {
        u32::try_from(self.ends.len()).unwrap_or(u32::MAX)
    }

    /// Where each scene's words are in the text. None if together they are not
    /// this text to the letter.
    pub fn spans(&self, scenes: &[Scene]) -> Option<Vec<Span>> {
        let mut at = 0;
        let mut next = 1;
        let mut spans = Vec::with_capacity(scenes.len());
        for scene in scenes {
            let words = scene.text.as_deref()?;
            if !self.text[at..].starts_with(words) {
                return None;
            }
            at += words.len();
            let last = u32::try_from(self.ends.binary_search(&at).ok()?).ok()? + 1;
            spans.push(Span { first: next, last });
            next = last + 1;
        }
        (at == self.text.len()).then_some(spans)
    }

    /// The whole text.
    pub fn whole(&self) -> Span {
        Span {
            first: 1,
            last: self.last(),
        }
    }

    /// Gives each scene its words from the text. Fails unless the scenes use
    /// every piece of `part` once and in order, and each cue is in its scene's
    /// words. `number` is the place of the first one in the session.
    pub fn fill(
        &self,
        part: Span,
        number: u32,
        scenes: Vec<PlannedScene>,
    ) -> Result<Vec<WrittenScene>, DomainError> {
        let mut next = part.first;
        let mut written = Vec::with_capacity(scenes.len());
        for (number, scene) in (number..).zip(scenes) {
            let Span { first, last } = scene.span;
            if first == 0 || last < first || last > self.last() {
                return Err(DomainError::BadSpan {
                    scene: number,
                    first,
                    last,
                    pieces: self.last(),
                });
            }
            if first > next {
                return Err(DomainError::PiecesLeft {
                    first: next,
                    last: first - 1,
                });
            }
            if first < next {
                return Err(DomainError::WrongPiece {
                    scene: number,
                    first,
                    expected: next,
                });
            }
            let text = self.run(scene.span);
            written.push(WrittenScene {
                id: scene.id,
                moment: scene.moment,
                cue: cue(text, &scene.cue).ok_or(DomainError::CueNotInWords { scene: number })?,
                page: None,
                subjects: scene.subjects,
                text: Some(text.to_owned()),
            });
            next = last + 1;
        }
        if next <= part.last {
            return Err(DomainError::PiecesLeft {
                first: next,
                last: part.last,
            });
        }
        Ok(written)
    }

    fn run(&self, span: Span) -> &str {
        let end = |piece: u32| match piece {
            0 => 0,
            n => self.ends[n as usize - 1],
        };
        &self.text[end(span.first - 1)..end(span.last)]
    }
}

struct After {
    ends_line: bool,
    ends_page: bool,
}

/// What comes after the last word of a piece.
fn after(piece: &str) -> After {
    let last = piece.rfind(char::is_alphanumeric).unwrap_or_default();
    let mut lines = piece[last..].split_inclusive('\n');
    After {
        ends_line: lines.next().is_some_and(|rest| rest.ends_with('\n')),
        // What follows the last break may only be the space before the next piece.
        ends_page: lines.any(|line| line.ends_with('\n') && line.trim().is_empty()),
    }
}

/// Words that are read aloud. A lone dash or star is none.
pub fn count_words(text: &str) -> usize {
    text.split_whitespace().filter(|w| sayable(w)).count()
}

fn sayable(word: &str) -> bool {
    word.chars().any(char::is_alphanumeric)
}

/// Whether a picture's words are far from the wanted number: over one and a half
/// times as many, or under half.
pub fn far_off(words: usize, pace: u32) -> bool {
    let pace = pace as usize;
    words * 2 > pace * 3 || words * 2 < pace
}

/// The cue as the author wrote it. Whoever chose it may have changed a quote mark
/// or a capital letter. The last place it stands is the nearest to the page turn.
fn cue(text: &str, wanted: &str) -> Option<String> {
    let plain = |word: &str| -> String {
        let letters = word.chars().filter(|c| c.is_alphanumeric());
        letters.flat_map(char::to_lowercase).collect()
    };
    let blocks = words(text);
    let lines = blocks.iter().flat_map(|block| match block {
        crate::Block::Paragraph(line) => std::slice::from_ref(line),
        crate::Block::SetApart(lines) => lines,
    });
    // A line joins its runs, because a word can be half in emphasis.
    let lines = lines.map(|line| line.iter().map(|run| run.text.as_str()).collect::<String>());
    let lines: Vec<String> = lines.collect();
    let said: Vec<&str> = lines
        .iter()
        .flat_map(|line| line.split_whitespace())
        .filter(|w| sayable(w))
        .collect();
    let all: Vec<String> = said.iter().map(|w| plain(w)).collect();
    let wanted = wanted.split_whitespace().filter(|w| sayable(w));
    let wanted: Vec<String> = wanted.map(plain).collect();
    if wanted.is_empty() {
        return None;
    }
    let at = all.windows(wanted.len()).rposition(|w| w == wanted)?;
    Some(said[at..at + wanted.len()].join(" "))
}

/// Where a new piece may start.
fn cuts(text: &str, by_line: bool) -> Vec<usize> {
    let mut cuts = Vec::new();
    let mut paragraph: Option<usize> = None;
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        let apart = line.trim_start().starts_with('>');
        if apart || line.trim().is_empty() {
            if let Some(start) = paragraph.take() {
                sentences(text, start..at, by_line, &mut cuts);
            }
        } else if paragraph.is_none() {
            paragraph = Some(at);
            cuts.push(at);
        }
        if apart {
            cuts.push(at);
        }
        at += line.len();
    }
    if let Some(start) = paragraph {
        sentences(text, start..at, by_line, &mut cuts);
    }
    cuts
}

/// The start of each sentence but the first in the paragraph `at`, and of each line
/// if those count. A wrong guess does no harm: it only moves a place where a scene
/// may start.
fn sentences(text: &str, at: Range<usize>, by_line: bool, cuts: &mut Vec<usize>) {
    let start = at.start;
    let paragraph = &text[at];
    let mut begins = 0;
    let mut stars = 0;
    for (i, word) in split_words(paragraph) {
        let rest = &paragraph[i + word.len()..];
        let next = rest.trim_start();
        let space = &rest[..rest.len() - next.len()];
        stars += word.matches('*').count();
        let closed = word.trim_end_matches(['"', '\'', '”', '’', ')', ']', '*', '_', '»']);
        let ends = closed.ends_with(['.', '!', '?', '…'])
            && !next.starts_with(char::is_lowercase)
            && !abbreviated(closed);
        let ends = ends || (by_line && space.contains('\n'));
        // Never inside `*stars*`, which would no longer be a pair.
        if ends && !next.is_empty() && stars % 2 == 0 {
            let cut = paragraph.len() - next.len();
            if cut > begins {
                cuts.push(start + cut);
                begins = cut;
            }
        }
    }
}

/// Each word with where it starts.
fn split_words(text: &str) -> impl Iterator<Item = (usize, &str)> {
    text.split_whitespace()
        .map(|word| (word.as_ptr() as usize - text.as_ptr() as usize, word))
}

/// `Mr.` and an initial such as `L.` end no sentence.
fn abbreviated(word: &str) -> bool {
    const SHORT: &[&str] = &[
        "Mr", "Mrs", "Ms", "Dr", "St", "Prof", "Capt", "Col", "Gen", "Rev", "Sr", "Jr", "No",
    ];
    let Some(word) = word.strip_suffix('.') else {
        return false;
    };
    let word = word.trim_start_matches(|c: char| !c.is_alphanumeric());
    let mut letters = word.chars();
    let initial = letters.next().is_some_and(char::is_uppercase) && letters.next().is_none();
    (initial && word != "I") || SHORT.contains(&word)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "\n  The sun slid down. \"Mr. Fen!\" said L. Owl.  It was\nlate… *Very late. Too\nlate.* Yes.\r\n\r\n* * *\n\n> Hop on,\n>\n> hop off.\nThen home.\n\n";

    fn pieces(text: &str) -> Vec<String> {
        let manuscript = Manuscript::new(text).unwrap();
        manuscript.pieces().map(str::to_owned).collect()
    }

    fn planned(first: u32, last: u32, cue: &str) -> PlannedScene {
        PlannedScene {
            id: None,
            span: Span { first, last },
            moment: "m".into(),
            cue: cue.into(),
            subjects: vec![],
        }
    }

    fn scenes(written: Vec<WrittenScene>) -> Vec<Scene> {
        let saved = crate::Session::empty(1);
        let matched = crate::match_scenes(&saved, &Default::default(), written).unwrap();
        matched.session.scenes
    }

    #[test]
    fn pieces_are_sentences_and_together_the_text_to_the_letter() {
        let pieces = pieces(TEXT);
        let seen: Vec<_> = pieces.iter().map(|p| p.trim()).collect();
        assert_eq!(
            seen,
            [
                "The sun slid down.",
                "\"Mr. Fen!\" said L. Owl.",
                "It was\nlate…",
                "*Very late. Too\nlate.*",
                "Yes.\r\n\r\n* * *",
                "> Hop on,\n>",
                "> hop off.",
                "Then home.",
            ]
        );
        assert_eq!(pieces.concat(), TEXT);
        for odd in [
            "one",
            "¿Qué? «Sí.» No.",
            "a.b. c",
            "* *\n\nhi",
            "…! x\u{a0}Y. Z",
        ] {
            assert_eq!(self::pieces(odd).concat(), odd);
        }
    }

    /// Each page as its pieces, and whether it is one picture.
    fn pages(text: &str, pace: u32) -> Vec<(String, bool)> {
        let manuscript = Manuscript::by_line(text).unwrap();
        let pieces: Vec<_> = manuscript.pieces().map(str::trim).collect();
        assert_eq!(manuscript.pieces().collect::<String>(), text);
        let mut next = 1;
        let mut pages = Vec::new();
        for page in manuscript.pages(pace) {
            assert_eq!(page.span.first, next);
            next = page.span.last + 1;
            let part = &pieces[page.span.first as usize - 1..page.span.last as usize];
            pages.push((part.join("|"), page.whole));
        }
        assert_eq!(next, manuscript.last() + 1);
        pages
    }

    fn all_whole(text: &str) -> Vec<String> {
        let pages = pages(text, 8);
        assert!(pages.iter().all(|(_, whole)| *whole), "{pages:?}");
        pages.into_iter().map(|(page, _)| page).collect()
    }

    #[test]
    fn a_short_page_between_blank_lines_is_one_picture() {
        let text = "\n\nUp, Tom!\n  Hop, hop.\r\n \r\n\nHop.\n\n* * *\n\nHop.\n\n\
                    > La la\n> la\n\nNight *night,\nTom*\n";
        assert_eq!(
            all_whole(text),
            [
                "Up, Tom!|Hop, hop.",
                "Hop.\n\n* * *",
                "Hop.",
                "> La la|> la",
                // A pair of stars is never torn.
                "Night *night,\nTom*",
            ]
        );
    }

    #[test]
    fn each_line_is_a_page_without_blank_lines_or_where_there_are_too_many() {
        let text = "Red ball\nBlue ball. Big ball!\n".repeat(5);
        let lines = ["Red ball", "Blue ball.|Big ball!"].repeat(5);
        assert_eq!(all_whole(&text), lines);
        assert_eq!(all_whole(&text[..30]), lines[..2]);
        assert_eq!(all_whole("red ball\nblue ball"), ["red ball", "blue ball"]);
        // Two lines between blank ones are few enough for one picture.
        let pages = all_whole(&format!("Play!\n\nRed ball\nBlue ball\n\n{text}"));
        assert_eq!(pages[..2], ["Play!", "Red ball|Blue ball"]);
        assert_eq!(pages[2..], lines);
    }

    #[test]
    fn a_long_page_is_for_the_planner_to_cut() {
        let wrapped = "The bear went up and up the hill to see what was there, and\n\
                       he saw a bee. Then the\nBear went all the way home again to bed.\n";
        let long = "One two three four five. ".repeat(5);
        for text in [wrapped, &long] {
            let pages = pages(text, 8);
            assert_eq!(pages.len(), 1, "{pages:?}");
            assert!(!pages[0].1, "{pages:?}");
        }
        // Nobody could cut this one.
        assert!(pages(&"word ".repeat(30), 8)[0].1);
    }

    #[test]
    fn by_line_there_are_more_places_to_cut_and_none_is_lost() {
        for text in [TEXT, "Mr.\nFox ran. He\nsat"] {
            let usual = Manuscript::new(text).unwrap();
            let by_line = Manuscript::by_line(text).unwrap();
            assert!(usual.ends.iter().all(|end| by_line.ends.contains(end)));
            assert!(by_line.ends.len() > usual.ends.len());
            assert!(usual.pages(8).is_empty());
        }
    }

    #[test]
    fn scenes_get_the_authors_words_exactly() {
        let manuscript = Manuscript::new(TEXT).unwrap();
        let plan = vec![planned(1, 3, "it was late"), planned(4, 8, "“Then Home”")];
        let written = manuscript.fill(manuscript.whole(), 1, plan).unwrap();
        let texts: Vec<_> = written.iter().map(|s| s.text.clone().unwrap()).collect();
        assert_eq!(texts.concat(), TEXT);
        // The cue is the author's, whatever was typed.
        assert_eq!(written[0].cue, "It was late…");
        assert_eq!(written[1].cue, "Then home.");

        let mut scenes = scenes(written);
        let spans = manuscript.spans(&scenes).unwrap();
        assert_eq!(
            spans,
            [Span { first: 1, last: 3 }, Span { first: 4, last: 8 }]
        );
        assert_eq!(manuscript.spans(&scenes[..1]), None);
        scenes[1].text = Some("Other words.".into());
        assert_eq!(manuscript.spans(&scenes), None);
        scenes[1].text = None;
        assert_eq!(manuscript.spans(&scenes), None);
    }

    #[test]
    fn every_piece_is_used_once_and_in_order() {
        let manuscript = Manuscript::new("One. Two. Three. Four.").unwrap();
        let whole = manuscript.whole();
        let error = |scenes| manuscript.fill(whole, 1, scenes).unwrap_err().to_string();
        let (one, two) = (planned(1, 1, "one"), planned(2, 4, "four"));
        for (scenes, expected) in [
            (vec![], "pieces 1 to 4 are in no scene"),
            (vec![one.clone()], "pieces 2 to 4 are in no scene"),
            (
                vec![two.clone(), one.clone()],
                "pieces 1 to 1 are in no scene",
            ),
            (
                vec![one.clone(), planned(3, 4, "four")],
                "pieces 2 to 2 are in no scene",
            ),
            (
                vec![planned(1, 2, "two"), two],
                "scene 2 starts at piece 2, and it must start at 3",
            ),
            (vec![planned(1, 5, "four")], "cannot go from 1 to 5"),
            (vec![one, planned(2, 1, "x")], "cannot go from 2 to 1"),
            (vec![planned(0, 4, "one")], "cannot go from 0 to 4"),
            (vec![planned(1, 4, "five")], "cue of scene 1"),
            (vec![planned(1, 4, "—")], "cue of scene 1"),
        ] {
            let error = error(scenes);
            assert!(error.contains(expected), "{error}");
        }
    }

    #[test]
    fn a_text_has_words_and_not_too_many() {
        assert!(Manuscript::new(" \n* *\n").is_err());
        assert!(Manuscript::new(&"word ".repeat(MOST_WORDS)).is_ok());
        let error = Manuscript::new(&"word ".repeat(MOST_WORDS + 1)).unwrap_err();
        assert!(error.to_string().contains("6001 words"), "{error}");
    }

    #[test]
    fn forty_words_is_near_forty_and_eighty_is_far() {
        let far: Vec<_> = [10, 19, 20, 40, 60, 61, 80]
            .into_iter()
            .filter(|w| far_off(*w, 40))
            .collect();
        assert_eq!(far, [10, 19, 61, 80]);
    }
}
