//! The public site: plain pages with their styles inside, no script, and only
//! the relative paths they are given for the site's own files.

use domain::Block;
use ports::driven::{BookLink, ShownBook, SiteText};

use crate::{escape, words};

pub fn home(text: &SiteText, books: &[BookLink]) -> String {
    let mut main = format!(
        "<h1>{}</h1>\n<div class=\"lead\">{}</div>\n",
        escape(&text.title),
        words(&domain::words(&text.lead)),
    );
    main.push_str("<h2>Examples</h2>\n<ul class=\"books\">\n");
    for book in books {
        let href = escape(&book.href);
        main.push_str(&format!(
            "<li><a href=\"{href}\"><img src=\"{}\" alt=\"\"><span>{}</span></a>{}</li>\n",
            escape(&book.cover),
            escape(&book.title),
            words(&book.about),
        ));
    }
    main.push_str("</ul>\n");
    for section in &text.sections {
        main.push_str(&format!(
            "<h2>{}</h2>\n{}\n",
            escape(&section.heading),
            words(&domain::words(&section.text)),
        ));
    }
    page(text, &text.title, None, &main)
}

pub fn book(text: &SiteText, book: &ShownBook) -> String {
    let mut main = format!(
        "<h1>{}</h1>\n<div class=\"lead\">{}</div>\n",
        escape(&book.title),
        words(&book.about),
    );
    for shown in &book.pages {
        // The first pictures show at once; the rest load as the reader comes to them.
        let lazy = if shown.number > 2 {
            " loading=\"lazy\""
        } else {
            ""
        };
        main.push_str(&format!(
            "<figure id=\"p{n}\"><img src=\"{}\" alt=\"Picture {n}\"{lazy}>\
             <figcaption><a href=\"#p{n}\" class=\"number\">{n}</a>{}</figcaption></figure>\n",
            escape(&shown.picture),
            words(&shown.words),
            n = shown.number,
        ));
    }
    let title = format!("{} · {}", book.title, text.title);
    page(text, &title, Some(&book.home), &main)
}

/// `home` is the way back to the home page, for any page but that one.
fn page(text: &SiteText, title: &str, home: Option<&str>, main: &str) -> String {
    let name = escape(&text.title);
    let top = match home {
        Some(home) => format!("<a href=\"{}\">{name}</a>", escape(home)),
        None => format!("<span>{name}</span>"),
    };
    let description = plain(&domain::words(&text.lead));
    format!(
        "<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
         <meta name=\"color-scheme\" content=\"light dark\">\
         <title>{}</title><meta name=\"description\" content=\"{}\">\
         <link rel=\"icon\" href=\"data:,\">\n<style>\n{}</style></head><body>\n\
         <header>{top}<nav><a href=\"{code}\">Code</a><a href=\"{author}\">Author</a></nav></header>\n\
         <main>\n{main}</main>\n\
         <footer><p>{}</p><p><a href=\"{code}\">The code</a> · <a href=\"{author}\">Bruno dos Santos</a></p></footer>\n\
         </body></html>\n",
        escape(title),
        escape(&description),
        include_str!("site.css"),
        escape(&text.credit),
        code = escape(&text.code),
        author = escape(&text.author_site),
    )
}

/// The words without their marks, for a summary.
fn plain(blocks: &[Block]) -> String {
    let lines = blocks.iter().flat_map(|block| match block {
        Block::Paragraph(line) => vec![line],
        Block::SetApart(lines) => lines.iter().collect(),
    });
    let text: Vec<String> = lines
        .map(|line| line.iter().map(|run| run.text.as_str()).collect())
        .collect();
    text.join(" ")
}
