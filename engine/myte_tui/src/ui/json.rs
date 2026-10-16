//! JSON values as readable text: one `key:` row per object entry, the way the frontend
//! shows tool call arguments. Tool calls and the tool schemas of the agent context use it.

use ratatui::prelude::*;
use serde_json::{Map, Value};

const KEY: Style = Style::new().add_modifier(Modifier::BOLD);

/// A JSON value as display text.
pub fn json_text(value: &Value) -> Text<'static> {
    match value {
        // Streaming case: arguments is the raw partial buffer wrapped as a
        // JSON string. Try to parse it as real JSON; if it parses, render
        // the parsed form. If not (partial), show the raw text so the user
        // sees live progress instead of an empty/escaped blob.
        Value::String(s) => match serde_json::from_str::<Value>(s) {
            Ok(parsed) => json_text(&parsed),
            Err(_) => Text::raw(s.replace("\\n", "\n")),
        },
        Value::Null => Text::default(),
        Value::Object(map) if !map.is_empty() => Text::from(record_lines(map, 0)),
        Value::Array(items) if is_list(items) => Text::from(item_lines(items, 0)),
        // Scalars, flat arrays, and the empty object render as pretty JSON,
        // matching the frontend's top-level fallback.
        other => {
            Text::raw(serde_json::to_string_pretty(other).unwrap_or_else(|_| other.to_string()))
        }
    }
}

/// One `key:` row per entry, two columns of indent per nesting level
/// (the frontend's `pl-4`). Scalars ride on the key line. Nested records,
/// lists and multiline strings break to indented lines below.
fn record_lines(map: &Map<String, Value>, indent: usize) -> Vec<Line<'static>> {
    let pad = "  ".repeat(indent);
    let mut out = Vec::new();

    for (key, value) in map {
        match value {
            Value::Object(inner) if !inner.is_empty() => {
                out.push(Line::from(vec![
                    Span::raw(pad.clone()),
                    Span::styled(format!("{key}:"), KEY),
                ]));
                out.extend(record_lines(inner, indent + 1));
            }
            Value::Array(items) if is_list(items) => {
                out.push(Line::from(vec![
                    Span::raw(pad.clone()),
                    Span::styled(format!("{key}:"), KEY),
                ]));
                out.extend(item_lines(items, indent + 1));
            }
            // A Line cannot hold '\n', so a multiline string splits:
            // head rides on the key row, body lines indent one level so
            // wrapped prose does not collide visually with sibling keys.
            Value::String(s) if s.contains('\n') => {
                let mut parts = s.lines();
                out.push(Line::from(vec![
                    Span::raw(pad.clone()),
                    Span::styled(format!("{key}: "), KEY),
                    Span::raw(parts.next().unwrap_or_default().to_owned()),
                ]));
                let body_pad = "  ".repeat(indent + 1);
                out.extend(parts.map(|part| Line::from(format!("{body_pad}{part}"))));
            }
            scalar => out.push(Line::from(vec![
                Span::raw(pad.clone()),
                Span::styled(format!("{key}: "), KEY),
                scalar_span(scalar),
            ])),
        }
    }
    out
}

/// True when the array holds a record or a list. Such an array shows as one `- ` item
/// per value. Other arrays stay on one line as compact JSON.
fn is_list(items: &[Value]) -> bool {
    items.iter().any(|item| match item {
        Value::Object(map) => !map.is_empty(),
        Value::Array(inner) => is_list(inner),
        _ => false,
    })
}

/// One `- ` item per value. The rows of a record or a list item align under its first row.
fn item_lines(items: &[Value], indent: usize) -> Vec<Line<'static>> {
    let pad = "  ".repeat(indent);
    let mut out = Vec::new();

    for item in items {
        let body = match item {
            Value::Object(map) if !map.is_empty() => record_lines(map, 0),
            Value::Array(inner) if is_list(inner) => item_lines(inner, 0),
            Value::String(s) if s.contains('\n') => {
                s.lines().map(|part| Line::from(part.to_owned())).collect()
            }
            scalar => vec![Line::from(scalar_span(scalar))],
        };
        for (n, mut line) in body.into_iter().enumerate() {
            let lead = if n == 0 { "- " } else { "  " };
            line.spans.insert(0, Span::raw(format!("{pad}{lead}")));
            out.push(line);
        }
    }
    out
}

/// Scalar mapping of the frontend's `renderValue`: string -> raw,
/// number/bool -> String(v), null -> italic `null` (the `<em>`),
/// arrays and anything else -> compact JSON (the `.otherwise` arm).
fn scalar_span(value: &Value) -> Span<'static> {
    match value {
        Value::String(s) => Span::raw(s.clone()),
        Value::Number(n) => Span::raw(n.to_string()),
        Value::Bool(b) => Span::raw(b.to_string()),
        Value::Null => Span::styled("null", Style::new().add_modifier(Modifier::ITALIC)),
        other => Span::raw(serde_json::to_string(other).unwrap_or_else(|_| other.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::ui::find::row_text;

    fn rows(value: Value) -> Vec<String> {
        json_text(&value).lines.iter().map(row_text).collect()
    }

    #[test]
    fn records_nest_and_scalars_ride_on_the_key_row() {
        let value = json!({ "at": "mill", "door": { "open": true, "keys": null } });
        assert_eq!(
            rows(value),
            ["at: mill", "door:", "  open: true", "  keys: null"]
        );
    }

    #[test]
    fn flat_arrays_stay_compact() {
        let value = json!({ "required": ["stamp"], "type": ["string", "null"] });
        assert_eq!(
            rows(value),
            [r#"required: ["stamp"]"#, r#"type: ["string","null"]"#]
        );
    }

    #[test]
    fn arrays_of_records_become_items() {
        let value = json!({
            "anyOf": [
                { "type": "string", "enum": ["edit", "play"] },
                { "type": "null" },
                "loose",
            ],
        });
        assert_eq!(
            rows(value),
            [
                "anyOf:",
                "  - type: string",
                r#"    enum: ["edit","play"]"#,
                "  - type: null",
                "  - loose",
            ]
        );
    }

    #[test]
    fn empty_records_show_as_json() {
        assert_eq!(rows(json!({ "properties": {} })), ["properties: {}"]);
        assert_eq!(rows(json!({})), ["{}"]);
    }
}
