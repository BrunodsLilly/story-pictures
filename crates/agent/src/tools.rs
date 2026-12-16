//! The tools of the language model, which are all it can do. None of them spends,
//! accepts, approves or allows anything: there is no port for that in this crate.

use domain::{PlannedScene, SceneId, Slug, Span, Subject, SubjectKind, plain_text};
use ports::{
    driving::{AppError, AppResult, Look, RunId},
    thinking::{Field, Shape, Tool, ToolCall, ToolResult, Value},
};

use crate::{Agent, MOST_LETTERS, input, run::Run, words};

/// More than this in one answer is a model running wild.
const MOST_CALLS: usize = 20;

fn field(name: &'static str, shape: Shape, about: &'static str) -> Field {
    Field {
        name,
        about,
        shape,
        required: true,
    }
}

fn optional(name: &'static str, shape: Shape, about: &'static str) -> Field {
    Field {
        required: false,
        ..field(name, shape, about)
    }
}

pub fn all() -> Vec<Tool> {
    let list = |shape| Shape::List(Box::new(shape));
    let subject = Shape::Fields(vec![
        field(
            "id",
            Shape::Text,
            "A short name that never changes: lowercase letters, digits and hyphens.",
        ),
        field(
            "kind",
            Shape::OneOf(vec!["character", "place", "thing"]),
            "An animal or a toy that acts is a character.",
        ),
        field("name", Shape::Text, "What the text calls them."),
        field(
            "description",
            Shape::Text,
            "What is seen, in 20 to 60 words.",
        ),
    ]);
    let scene = Shape::Fields(vec![
        field("first", Shape::Whole, "The number of its first piece."),
        field("last", Shape::Whole, "The number of its last piece."),
        field("moment", Shape::Text, "What the picture shows."),
        field("cue", Shape::Text, "The last few words of its pieces."),
        field(
            "who",
            list(Shape::Text),
            "The ids of everyone and everything from the cast in the picture.",
        ),
        optional(
            "id",
            Shape::Text,
            "The id of the saved scene that this one stands for, if there is one.",
        ),
    ]);
    vec![
        Tool {
            name: "read_book",
            about: "Gives the text in numbered pieces, and the cast and the scenes that are \
                    saved now.",
            input: vec![],
        },
        Tool {
            name: "save_cast",
            about: "Saves the title, the style, and the cast members that are new or change. \
                    The others stay. Says whose sheet must be drawn again.",
            input: vec![
                optional(
                    "title",
                    Shape::Text,
                    "The title of the book. Leave it out to keep the saved one.",
                ),
                optional(
                    "style",
                    Shape::Text,
                    "One line on how every picture is drawn. Leave it out to keep the saved \
                     one.",
                ),
                field("cast", list(subject), "Those who are new or change."),
            ],
        },
        Tool {
            name: "save_scenes",
            about: "Saves scenes in place of those that have the same pieces now. The first \
                    time, it needs all the scenes of the book, in order.",
            input: vec![field("scenes", list(scene), "In order, with no gaps.")],
        },
        Tool {
            name: "draw_again",
            about: "Says which sheets and pictures that exist already should be drawn again. \
                    Each list takes the place of the one before; one that is left out \
                    stays. The parent is shown the price first and can say no.",
            input: vec![
                optional("sheets", list(Shape::Text), "Ids from the cast, or none."),
                optional("pictures", list(Shape::Text), "Ids of scenes, or none."),
            ],
        },
        Tool {
            name: "ask_person",
            about: "Asks the parent one short question. Use it only if you cannot go on \
                    without the answer.",
            input: vec![field("question", Shape::Text, "In plain words.")],
        },
    ]
}

impl Agent {
    /// Runs each call in order. What fails goes back to the model, which can fix
    /// it.
    pub(crate) fn use_tools(
        &self,
        id: &RunId,
        run: &mut Run,
        calls: &[ToolCall],
    ) -> Vec<ToolResult> {
        let results = (0..).zip(calls).map(|(i, call)| {
            let result = if i < MOST_CALLS {
                self.use_tool(id, run, call)
            } else {
                Err(format!("too many calls at once; the most is {MOST_CALLS}"))
            };
            ToolResult {
                call: call.id.clone(),
                name: call.name.clone(),
                failed: result.is_err(),
                text: result.unwrap_or_else(|why| why),
            }
        });
        results.collect()
    }

    fn use_tool(&self, id: &RunId, run: &mut Run, call: &ToolCall) -> Result<String, String> {
        let tools = all();
        let Some(tool) = tools.iter().find(|tool| tool.name == call.name) else {
            let names: Vec<_> = tools.iter().map(|tool| tool.name).collect();
            return Err(format!(
                "there is no such tool. There are: {}",
                names.join(", ")
            ));
        };
        input::check(&call.input, &tool.input)?;
        let result = match tool.name {
            "read_book" => self.read_book(run),
            "save_cast" => self.save_cast(id, run, &call.input),
            "save_scenes" => self.save_scenes(run, &call.input),
            "draw_again" => self.draw_again(id, run, &call.input),
            _ => ask_person(run, &call.input),
        };
        result.map_err(|error| {
            // Nothing the model can fix, such as a full disk.
            if let AppError::Outside(error) = &error {
                run.trouble = Some(error.to_string());
            }
            error.to_string()
        })
    }

    fn read_book(&self, run: &Run) -> AppResult<String> {
        let book = self.plan.book(&run.text)?;
        let mut sheets = Vec::new();
        for subject in book.story.iter().flat_map(|story| &story.subjects) {
            sheets.extend(self.sheet(&run.text.story, &subject.slug)?);
        }
        let pictured = if book.scenes.is_empty() {
            Vec::new()
        } else {
            self.pictured(&run.text)?
        };
        Ok(words::book(&run.text, &book, &sheets, &pictured))
    }

    fn save_cast(&self, id: &RunId, run: &mut Run, input: &Value) -> AppResult<String> {
        let subjects = input::list(input, "cast").iter().map(|subject| {
            Ok(Subject {
                slug: Slug::parse(input::text(subject, "id"))?,
                name: input::text(subject, "name").to_owned(),
                kind: match input::text(subject, "kind") {
                    "character" => SubjectKind::Character,
                    "place" => SubjectKind::Place,
                    _ => SubjectKind::Thing,
                },
                description: input::text(subject, "description").to_owned(),
            })
        });
        let given = |name| Some(input::text(input, name).to_owned()).filter(|t| !t.is_empty());
        let look = Look {
            title: given("title"),
            style: given("style"),
            subjects: subjects.collect::<AppResult<_>>()?,
        };
        let unfit = self.plan.set_look(id, &run.text, look)?;
        if unfit.is_empty() {
            return Ok("Saved.".into());
        }
        let names: Vec<_> = unfit.iter().map(Slug::as_str).collect();
        let names = names.join(", ");
        run.redo_sheets.extend(unfit);
        Ok(format!(
            "Saved. These sheets no longer fit and will be drawn again: {names}. Pictures that \
             were drawn from them stay, unless you ask for them with draw_again."
        ))
    }

    fn save_scenes(&self, run: &mut Run, input: &Value) -> AppResult<String> {
        let scenes = input::list(input, "scenes").iter().map(|scene| {
            let id = Some(input::text(scene, "id")).filter(|id| !id.is_empty());
            let who = input::texts(scene, "who").map(Slug::parse);
            Ok(PlannedScene {
                id: id.map(SceneId::parse).transpose()?,
                span: Span {
                    first: input::whole(scene, "first"),
                    last: input::whole(scene, "last"),
                },
                moment: input::text(scene, "moment").to_owned(),
                cue: input::text(scene, "cue").to_owned(),
                subjects: who.collect::<Result<_, _>>()?,
            })
        });
        let scenes = scenes.collect::<AppResult<_>>()?;
        let book = self.plan.set_scenes(&run.text, scenes)?;
        run.redo_pictures
            .retain(|id| book.scenes.iter().any(|s| s.scene.id == *id));
        Ok(words::saved_scenes(&run.text, &book))
    }

    fn draw_again(&self, run_id: &RunId, run: &mut Run, input: &Value) -> AppResult<String> {
        let mut sheets = Vec::new();
        let mut approved = Vec::new();
        for id in input::texts(input, "sheets") {
            let id = Slug::parse(id)?;
            // Fails if there is none to draw again.
            if self.sheets.sheet(&run.text.story, &id)?.approved {
                approved.push(id.clone());
            }
            sheets.push(id);
        }
        // Nothing would be drawn without a yes to the price. This is so that nobody is
        // asked to pay again for a sheet they approved.
        if !approved.is_empty() && !self.plan.asked(run_id) {
            return Err(AppError::LookApproved {
                style: false,
                subjects: approved,
            });
        }
        let mut pictures = Vec::new();
        let book = self.plan.book(&run.text)?;
        for id in input::texts(input, "pictures") {
            let id = SceneId::parse(id)?;
            if book.scenes.iter().all(|s| s.scene.id != id) {
                return Err(AppError::NotFound(format!("scene called {id}")));
            }
            pictures.push(id);
        }
        if input::given(input, "sheets") {
            run.redo_sheets = sheets;
        }
        if input::given(input, "pictures") {
            run.redo_pictures = pictures;
        }
        Ok(words::to_draw_again(&run.redo_sheets, &run.redo_pictures))
    }
}

fn ask_person(run: &mut Run, input: &Value) -> AppResult<String> {
    let question = plain_text(input::text(input, "question"), MOST_LETTERS);
    if question.is_empty() {
        return Err(AppError::Rule(domain::DomainError::Empty(
            "the question".into(),
        )));
    }
    run.question = Some(question);
    Ok("The parent was asked. Their answer comes next.".into())
}
