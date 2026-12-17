//! Tools and their input as JSON, which every provider writes in the same way.

use ports::thinking::{Field, Shape, Value};
use serde_json::{Map, Value as Json, json};

/// The items, or none if it is no list.
pub fn items(list: &Json) -> impl Iterator<Item = &Json> {
    list.as_array().into_iter().flatten()
}

/// What the model wrote as the input of a tool.
pub fn value(json: &Json) -> Value {
    match json {
        Json::Null => Value::Nothing,
        Json::Bool(truth) => Value::Truth(*truth),
        Json::Number(number) => Value::Number(number.as_f64().unwrap_or(f64::NAN)),
        Json::String(text) => Value::Text(text.clone()),
        Json::Array(items) => Value::List(items.iter().map(value).collect()),
        Json::Object(fields) => {
            let fields = fields.iter().map(|(name, v)| (name.clone(), value(v)));
            Value::Fields(fields.collect())
        }
    }
}

/// The JSON Schema of an object with these fields.
pub fn object(fields: &[Field]) -> Json {
    let properties: Map<String, Json> = fields
        .iter()
        .map(|field| {
            let mut schema = schema(&field.shape);
            schema["description"] = field.about.into();
            (field.name.to_owned(), schema)
        })
        .collect();
    let required = fields.iter().filter(|f| f.required).map(|f| f.name);
    json!({
        "type": "object",
        "properties": properties,
        "required": required.collect::<Vec<_>>(),
    })
}

fn schema(shape: &Shape) -> Json {
    match shape {
        Shape::Text => json!({"type": "string"}),
        Shape::Whole => json!({"type": "integer"}),
        Shape::OneOf(values) => json!({"type": "string", "enum": values}),
        Shape::List(item) => json!({"type": "array", "items": schema(item)}),
        Shape::Fields(fields) => object(fields),
    }
}

/// The events of an answer that was streamed, or None if one of them cannot be
/// read: <https://html.spec.whatwg.org/multipage/server-sent-events.html>
pub fn events(stream: &str) -> Option<Vec<Json>> {
    let mut events = Vec::new();
    let mut data = String::new();
    // One more empty line, because the last event may lack its own.
    for line in stream.lines().chain([""]) {
        if let Some(more) = line.strip_prefix("data:") {
            if !data.is_empty() {
                data.push('\n');
            }
            data.push_str(more.strip_prefix(' ').unwrap_or(more));
        } else if line.is_empty() && !data.is_empty() {
            if data == "[DONE]" {
                break;
            }
            events.push(serde_json::from_str(&data).ok()?);
            data.clear();
        }
    }
    Some(events)
}
