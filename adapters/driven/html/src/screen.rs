use domain::Audience;
use ports::driven::{Booklet, BookletPage};

use crate::{cue, escape, picture, words};

/// Lets the page show its own pictures and run its own script, and reach nothing.
const POLICY: &str =
    "default-src 'none'; img-src data:; style-src 'unsafe-inline'; script-src 'unsafe-inline'";

pub fn document(booklet: &Booklet) -> String {
    let title = escape(&booklet.title);
    let session = booklet.session;
    let large = match booklet.audience {
        Audience::Child => "",
        Audience::Toddler => include_str!("screen_large.css"),
    };
    let pages: String = booklet.pages.iter().map(section).collect();
    format!(
        "<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\">\
         <meta http-equiv=\"Content-Security-Policy\" content=\"{POLICY}\">\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1, viewport-fit=cover\">\
         <title>{title}, part {session}</title>\n<style>\n{}{large}</style></head><body>\n\
         <main tabindex=\"-1\">\n\
         <section class=\"title\"><h1>{title}</h1><p>Part {session}</p></section>\n\
         {pages}</main>\n\
         <nav hidden>\
         <div><button id=\"smaller\" aria-label=\"Smaller text\">A−</button>\
         <button id=\"larger\" aria-label=\"Larger text\">A+</button></div>\
         <span id=\"place\"></span>\
         <div><button id=\"back\" aria-label=\"Page before\">‹</button>\
         <button id=\"next\" aria-label=\"Next page\">›</button></div></nav>\n\
         <script>\n{}</script></body></html>\n",
        include_str!("screen.css"),
        include_str!("screen.js"),
    )
}

fn section(page: &BookletPage) -> String {
    let (class, below) = if page.words.is_empty() {
        let caption = format!("<div class=\"cue\">{}</div>", cue(page));
        ("alone", caption)
    } else {
        ("told", words(&page.words))
    };
    format!(
        "<section class=\"{class}\">{}{below}</section>\n",
        picture(page)
    )
}
