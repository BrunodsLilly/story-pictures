use domain::{Audience, Block, Line};
use ports::driven::{Booklet, BookletPage};

use crate::{cue, escape, picture, words};

pub fn document(booklet: &Booklet) -> String {
    let title = escape(&booklet.title);
    let session = booklet.session;
    let (room, large) = match booklet.audience {
        Audience::Child => (USUAL, ""),
        Audience::Toddler => (LARGE, include_str!("print_large.css")),
    };
    let mut out = format!(
        "<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\">\
         <title>{title}, part {session}</title>\n<style>\n{}{large}</style></head><body>\n\
         <section class=\"title\"><h1>{title}</h1><p>Part {session}</p></section>\n",
        include_str!("print.css")
    );
    for page in &booklet.pages {
        out.push_str(&sheet(page, &room));
    }
    out.push_str("</body></html>\n");
    out
}

fn sheet(page: &BookletPage, room: &Room) -> String {
    let layout = layout(&page.words, room);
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

/// What fits under and beside a picture: how many letters in a line, and how many
/// lines.
struct Room {
    under: (usize, f64),
    beside: (usize, f64),
}

/// At the font sizes of `print.css`.
const USUAL: Room = Room {
    under: (95, 6.0),
    beside: (38, 24.0),
};
/// At those of `print_large.css`.
const LARGE: Room = Room {
    under: (44, 4.5),
    beside: (18, 13.0),
};

/// A class in `print.css`. A bad guess costs looks, never words.
fn layout(words: &[Block], room: &Room) -> &'static str {
    let fits = |(width, lines)| height(words, width) <= lines;
    if words.is_empty() {
        "alone"
    } else if fits(room.under) {
        "under"
    } else if fits(room.beside) {
        "beside"
    } else {
        "long"
    }
}

/// In lines, with half a line after each block.
fn height(words: &[Block], width: usize) -> f64 {
    let lines = |line: &Line| {
        let text: String = line.iter().map(|run| run.text.as_str()).collect();
        let lines = text.split('\n');
        let lines = lines.map(|line| line.chars().count().div_ceil(width).max(1));
        lines.sum::<usize>()
    };
    let blocks = words.iter().map(|block| match block {
        Block::Paragraph(text) => lines(text),
        Block::SetApart(text) => text.iter().map(lines).sum(),
    });
    blocks.map(|lines: usize| lines as f64 + 0.5).sum()
}
