//! The words read aloud with a picture, kept as plain text with three marks
//! taken from Markdown: a blank line starts a paragraph, `*stars*` give
//! emphasis, and lines that start with `>` are set apart and keep their line
//! breaks, as a song or a letter does. Everything else is printed as typed.

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    Paragraph(Line),
    /// Line by line. An empty line separates verses.
    SetApart(Vec<Line>),
}

pub type Line = Vec<Run>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    pub text: String,
    pub emphasis: bool,
}

/// The lines of a paragraph are joined: where they break only suits the file.
pub fn words(text: &str) -> Vec<Block> {
    blocks(text, " ")
}

/// As [`words`], for a text whose line breaks are the author's. They stay in the
/// runs, as `\n`.
pub fn words_by_line(text: &str) -> Vec<Block> {
    blocks(text, "\n")
}

fn blocks(text: &str, between: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut paragraph: Vec<&str> = Vec::new();
    for line in text.lines().map(str::trim) {
        if let Some(apart) = line.strip_prefix('>') {
            end(&mut paragraph, between, &mut blocks);
            let line = runs(apart.trim());
            match blocks.last_mut() {
                Some(Block::SetApart(lines)) => lines.push(line),
                _ => blocks.push(Block::SetApart(vec![line])),
            }
        } else if line.is_empty() {
            end(&mut paragraph, between, &mut blocks);
        } else {
            paragraph.push(line);
        }
    }
    end(&mut paragraph, between, &mut blocks);
    blocks
}

fn end(paragraph: &mut Vec<&str>, between: &str, blocks: &mut Vec<Block>) {
    if !paragraph.is_empty() {
        blocks.push(Block::Paragraph(runs(&paragraph.join(between))));
        paragraph.clear();
    }
}

fn runs(text: &str) -> Line {
    let mut line = Line::new();
    let mut plain = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('*') {
        plain.push_str(before);
        // A star that opens nothing is only a star, as in `* * *`.
        match after.split_once('*').filter(|(inside, _)| hugged(inside)) {
            Some((inside, after)) => {
                push(&mut line, std::mem::take(&mut plain), false);
                push(&mut line, inside.to_owned(), true);
                rest = after;
            }
            None => {
                plain.push('*');
                rest = after;
            }
        }
    }
    plain.push_str(rest);
    push(&mut line, plain, false);
    line
}

fn hugged(inside: &str) -> bool {
    !inside.is_empty() && inside.trim() == inside
}

fn push(line: &mut Line, text: String, emphasis: bool) {
    if !text.is_empty() {
        line.push(Run { text, emphasis });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(text: &str) -> Run {
        Run {
            text: text.into(),
            emphasis: false,
        }
    }

    fn strong(text: &str) -> Run {
        Run {
            text: text.into(),
            emphasis: true,
        }
    }

    #[test]
    fn blank_lines_separate_paragraphs_and_other_line_breaks_do_not() {
        assert_eq!(
            words("\nOne stone,\ntwo stones.\n\n\n  Three!\n"),
            [
                Block::Paragraph(vec![plain("One stone, two stones.")]),
                Block::Paragraph(vec![plain("Three!")]),
            ]
        );
        assert!(words(" \n\n").is_empty());
    }

    #[test]
    fn by_line_the_breaks_inside_a_paragraph_stay() {
        assert_eq!(
            words_by_line("Milk!\n  Lap, *lap,\nlap*.\r\n\n> Yum\n"),
            [
                Block::Paragraph(vec![plain("Milk!\nLap, "), strong("lap,\nlap"), plain(".")]),
                Block::SetApart(vec![vec![plain("Yum")]]),
            ]
        );
    }

    #[test]
    fn set_apart_lines_keep_their_breaks_and_verses() {
        assert_eq!(
            words("She sang:\n> Moon, *moon*,\n> come soon\n>\n> again\nAnd slept."),
            [
                Block::Paragraph(vec![plain("She sang:")]),
                Block::SetApart(vec![
                    vec![plain("Moon, "), strong("moon"), plain(",")],
                    vec![plain("come soon")],
                    vec![],
                    vec![plain("again")],
                ]),
                Block::Paragraph(vec![plain("And slept.")]),
            ]
        );
    }

    #[test]
    fn a_star_that_opens_nothing_stays() {
        for text in ["* * *", "2 * 3", "a star * here", "*", "**", "open *only"] {
            assert_eq!(words(text), [Block::Paragraph(vec![plain(text)])], "{text}");
        }
        assert_eq!(
            words("a *very long* way"),
            [Block::Paragraph(vec![
                plain("a "),
                strong("very long"),
                plain(" way")
            ])]
        );
    }
}
