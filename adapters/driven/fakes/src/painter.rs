use std::sync::Mutex;

use domain::{Cost, Image, ImageFormat, SizeLimit};
use ports::driven::{PaintRequest, Painter, Painting, PortError, PortResult};

/// Draws a labelled placeholder card, so the whole app can run for free.
#[derive(Default)]
pub struct PretendPainter {
    cost: Cost,
    /// Instead of `pretend`.
    model: Option<&'static str>,
    fails_after: Option<usize>,
    /// Instead of all that a scene may have.
    most_sheets: Option<usize>,
    requests: Mutex<Vec<PaintRequest>>,
}

impl PretendPainter {
    pub fn costing(micros: u64) -> Self {
        Self {
            cost: Cost::micros(micros),
            ..Self::default()
        }
    }

    pub fn failing_after(pictures: usize) -> Self {
        Self {
            fails_after: Some(pictures),
            ..Self::default()
        }
    }

    pub fn called(mut self, model: &'static str) -> Self {
        self.model = Some(model);
        self
    }

    pub fn taking(mut self, sheets: usize) -> Self {
        self.most_sheets = Some(sheets);
        self
    }

    /// Every request that arrived, also those that failed.
    pub fn requests(&self) -> Vec<PaintRequest> {
        self.requests.lock().expect("a test panicked").clone()
    }
}

impl Painter for PretendPainter {
    fn model(&self) -> &str {
        self.model.unwrap_or("pretend")
    }

    fn ready(&self) -> PortResult<()> {
        Ok(())
    }

    fn estimate(&self, _sheets: usize) -> Cost {
        self.cost
    }

    fn sheet_limit(&self) -> SizeLimit {
        SizeLimit {
            long_side: 1_000,
            bytes: 100_000,
        }
    }

    fn most_sheets(&self) -> usize {
        self.most_sheets
            .unwrap_or(domain::MAX_CHARACTERS + domain::MAX_OBJECT_SHEETS)
    }

    fn paint(&self, request: &PaintRequest) -> PortResult<Painting> {
        let mut requests = self.requests.lock().expect("a test panicked");
        requests.push(request.clone());
        if self.fails_after.is_some_and(|n| requests.len() > n) {
            return Err(PortError::new("drawing", "the pretend painter gave up"));
        }
        Ok(Painting {
            image: card(&request.prompt, request.sheets.len()),
            cost: self.cost,
        })
    }
}

fn card(prompt: &str, sheets: usize) -> Image {
    let first = prompt.lines().next().unwrap_or_default();
    let mut lines = vec![String::new()];
    for word in first.split_whitespace() {
        let line = lines.last_mut().expect("starts with one line");
        if !line.is_empty() && line.len() + word.len() > 46 {
            lines.push(word.to_owned());
        } else {
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
    }
    let text: String = lines
        .iter()
        .take(8)
        .enumerate()
        .map(|(i, line)| {
            let y = 360 + i * 64;
            format!(
                "<text x=\"120\" y=\"{y}\" font-size=\"48\">{}</text>",
                escape(line)
            )
        })
        .collect();
    let svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 1600 900\" \
         font-family=\"Georgia,serif\" fill=\"#15363b\">\
         <rect width=\"1600\" height=\"900\" fill=\"#d3ebe7\"/>\
         <path d=\"M0 760Q400 640 800 740T1600 700V900H0Z\" fill=\"#7fb8a4\"/>\
         <circle cx=\"1380\" cy=\"170\" r=\"80\" fill=\"#ffe08a\"/>\
         <text x=\"120\" y=\"200\" font-size=\"40\">Pretend picture. Sheets attached: {sheets}</text>\
         {text}</svg>"
    );
    Image {
        format: ImageFormat::Svg,
        bytes: svg.into_bytes(),
    }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}
