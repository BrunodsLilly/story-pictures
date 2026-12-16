//! Checks what a model gave to a tool against what the tool asks for, and reads it.

use ports::thinking::{Field, Shape, Value};

/// Beyond this no whole number in a tool has a meaning.
const MOST: f64 = 1_000_000.0;

/// Says what is wrong, for the model to fix.
pub fn check(input: &Value, fields: &[Field]) -> Result<(), String> {
    object(input, fields, "the input")
}

fn object(value: &Value, fields: &[Field], at: &str) -> Result<(), String> {
    let given = match value {
        Value::Fields(given) => given.as_slice(),
        // What some models send to a tool that takes nothing.
        Value::Nothing => &[],
        _ => return Err(format!("{at} must be an object")),
    };
    if let Some((name, _)) = given
        .iter()
        .find(|(name, _)| fields.iter().all(|f| f.name != name))
    {
        let name: String = name.chars().take(40).collect();
        return Err(format!("{at} has no field called {name}"));
    }
    for field in fields {
        let at = format!("{} in {at}", field.name);
        match present(value, field.name) {
            Some(value) => fits(value, &field.shape, &at)?,
            None if field.required => return Err(format!("{at} is missing")),
            None => {}
        }
    }
    Ok(())
}

fn fits(value: &Value, shape: &Shape, at: &str) -> Result<(), String> {
    match (shape, value) {
        (Shape::Text, Value::Text(_)) => Ok(()),
        (Shape::Text, _) => Err(format!("{at} must be text")),
        (Shape::Whole, Value::Number(n)) if n.fract() == 0.0 && (0.0..=MOST).contains(n) => Ok(()),
        (Shape::Whole, _) => Err(format!("{at} must be a whole number")),
        (Shape::OneOf(values), Value::Text(text)) if values.contains(&text.as_str()) => Ok(()),
        (Shape::OneOf(values), _) => Err(format!("{at} must be one of: {}", values.join(", "))),
        (Shape::List(shape), Value::List(items)) => (1..)
            .zip(items)
            .try_for_each(|(n, item)| fits(item, shape, &format!("item {n} of {at}"))),
        (Shape::List(_), _) => Err(format!("{at} must be a list")),
        (Shape::Fields(fields), value) => object(value, fields, at),
    }
}

/// A field that was left empty on purpose is as good as none.
fn present<'a>(value: &'a Value, name: &str) -> Option<&'a Value> {
    value.field(name).filter(|v| **v != Value::Nothing)
}

pub fn given(value: &Value, name: &str) -> bool {
    present(value, name).is_some()
}

// After `check`, only a field that may be missing gives nothing here.

pub fn text<'a>(value: &'a Value, name: &str) -> &'a str {
    match present(value, name) {
        Some(Value::Text(text)) => text,
        _ => "",
    }
}

pub fn whole(value: &Value, name: &str) -> u32 {
    match present(value, name) {
        // `check` made sure that it fits.
        Some(Value::Number(n)) => *n as u32,
        _ => 0,
    }
}

pub fn list<'a>(value: &'a Value, name: &str) -> &'a [Value] {
    match present(value, name) {
        Some(Value::List(items)) => items,
        _ => &[],
    }
}

pub fn texts<'a>(value: &'a Value, name: &str) -> impl Iterator<Item = &'a str> {
    list(value, name).iter().filter_map(|item| match item {
        Value::Text(text) => Some(text.as_str()),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(name: &'static str, shape: Shape, required: bool) -> Field {
        Field {
            name,
            about: "",
            shape,
            required,
        }
    }

    fn birds() -> Vec<Field> {
        let bird = vec![
            field("kind", Shape::OneOf(vec!["owl", "wren"]), true),
            field("number", Shape::Whole, true),
            field("note", Shape::Text, false),
        ];
        vec![field(
            "birds",
            Shape::List(Box::new(Shape::Fields(bird))),
            true,
        )]
    }

    fn fields(fields: Vec<(&str, Value)>) -> Value {
        Value::Fields(fields.into_iter().map(|(n, v)| (n.into(), v)).collect())
    }

    fn bird(kind: &str, number: Value) -> Vec<(&str, Value)> {
        vec![("kind", Value::Text(kind.into())), ("number", number)]
    }

    #[test]
    fn says_what_is_wrong_and_where() {
        let two = || Value::Number(2.0);
        let one = |bird| fields(vec![("birds", Value::List(vec![fields(bird)]))]);
        let mut noted = bird("owl", two());
        noted.push(("note", Value::Nothing));
        assert_eq!(check(&one(noted), &birds()), Ok(()));
        let mut odd = bird("owl", two());
        odd.push(("wings", two()));
        for (input, wrong) in [
            (Value::Nothing, "birds in the input is missing"),
            (Value::Truth(true), "the input must be an object"),
            (
                fields(vec![("birds", two())]),
                "birds in the input must be a list",
            ),
            (
                one(bird("bat", two())),
                "kind in item 1 of birds in the input must be one of: owl, wren",
            ),
            (
                one(bird("owl", Value::Number(1.5))),
                "number in item 1 of birds in the input must be a whole number",
            ),
            (
                one(bird("owl", Value::Number(-1.0))),
                "number in item 1 of birds in the input must be a whole number",
            ),
            (
                one(bird("owl", Value::Number(f64::NAN))),
                "number in item 1 of birds in the input must be a whole number",
            ),
            (
                one(odd),
                "item 1 of birds in the input has no field called wings",
            ),
        ] {
            assert_eq!(check(&input, &birds()), Err(wrong.to_owned()));
        }
        assert_eq!(check(&Value::Nothing, &[]), Ok(()));
    }
}
