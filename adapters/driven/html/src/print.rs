use domain::{Block, Line};
use ports::driven::{Booklet, BookletPage};

use crate::{cue, escape, picture, words};

pub fn document(booklet: &Booklet) -> String {
    let title = escape(&booklet.title);
    let session = booklet.session;
    let mut out = format!(
        "<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\">\
         <title>{title}, part {session}</title>\n<style>\n{}</style></head><body>\n\
         <section class=\"title\"><h1>{title}</h1><p>Part {session}</p></section>\n",
        include_str!("print.css")
    );
    for page in &booklet.pages {
        out.push_str(&sheet(page));
    }
    out.push_str("</body></html>\n");
    out
}

fn sheet(page: &BookletPage) -> String {
    let layout = layout(&page.words);
    let mut notes = Vec::new();
    if let Some(number) = page.page {
        notes.push(format!("Book page {number}."));
    }
    let mut text = String::new();
    if page.words.is_empty() {
        notes.push(cue(page));
    } else {
        text = words(&page.words);
    }
    format!(
        "<section class=\"{layout}\">{}{text}<footer><div>{}</div><span>{}</span></footer></section>\n",
        picture(page),
        notes.join(" "),
        page.number,
    )
}

/// A class in `print.css`. The widths and heights are what fits there, counted
/// in letters and lines of its font sizes. A bad guess costs looks, never words.
fn layout(words: &[Block]) -> &'static str {
    if words.is_empty() {
        "alone"
    } else if height(words, 95) <= 6.0 {
        "under"
    } else if height(words, 38) <= 24.0 {
        "beside"
    } else {
        "long"
    }
}

/// In lines, with half a line after each block.
fn height(words: &[Block], width: usize) -> f64 {
    let lines = |line: &Line| {
        let letters: usize = line.iter().map(|run| run.text.chars().count()).sum();
        letters.div_ceil(width).max(1)
    };
    let blocks = words.iter().map(|block| match block {
        Block::Paragraph(text) => lines(text),
        Block::SetApart(text) => text.iter().map(lines).sum(),
    });
    blocks.map(|lines: usize| lines as f64 + 0.5).sum()
}
