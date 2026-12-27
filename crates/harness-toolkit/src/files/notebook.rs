// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A notebook as text: each cell under a mark, code outputs after it,
//! images named and never inlined.

use serde_json::Value;

/// Output text of one cell shown at most, in bytes.
const OUTPUT_MAX: usize = 2_000;
/// Traceback lines shown at most.
const TRACE_MAX: usize = 10;

/// A string, or a list of strings joined without a separator.
fn joined(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).collect(),
        _ => String::new(),
    }
}

fn line(s: &str) -> String {
    if s.is_empty() || s.ends_with('\n') {
        s.to_owned()
    } else {
        format!("{s}\n")
    }
}

/// Terminal colour codes removed.
fn plain(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' && chars.peek() == Some(&'[') {
            for d in chars.by_ref() {
                if d.is_ascii_alphabetic() {
                    break;
                }
            }
            continue;
        }
        out.push(c);
    }
    out
}

fn output(o: &Value) -> String {
    let data = o.get("data");
    match o.get("output_type").and_then(Value::as_str).unwrap_or("") {
        "stream" => line(&joined(o.get("text"))),
        "execute_result" | "display_data" => {
            let mut s = line(&joined(data.and_then(|d| d.get("text/plain"))));
            if let Some(Value::Object(map)) = data {
                for (k, v) in map {
                    if let Some(sub) = k.strip_prefix("image/") {
                        let kib = ((joined(Some(v)).len() * 3 / 4) as f64 / 1024.0)
                            .round()
                            .max(1.0);
                        s.push_str(&format!(
                            "(image output, {}, {kib} KiB)\n",
                            sub.to_uppercase()
                        ));
                    }
                }
            }
            s
        }
        "error" => {
            let name = o.get("ename").and_then(Value::as_str).unwrap_or("");
            let value = o.get("evalue").and_then(Value::as_str).unwrap_or("");
            let mut s = format!("{name}: {value}\n");
            if let Some(Value::Array(t)) = o.get("traceback") {
                for l in t.iter().filter_map(Value::as_str).take(TRACE_MAX) {
                    s.push_str(&line(&plain(l)));
                }
            }
            s
        }
        other => format!("(output of kind {other})\n"),
    }
}

fn cut(s: String) -> String {
    if s.len() <= OUTPUT_MAX {
        return s;
    }
    let mut end = OUTPUT_MAX;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    format!(
        "{}\n({} more bytes)\n",
        s[..end].trim_end_matches('\n'),
        s.len() - end
    )
}

/// A notebook as text, and its cell count; `Err` is the reason.
pub fn render(source: &str) -> Result<(String, usize), String> {
    let doc: Value = serde_json::from_str(source).map_err(|e| e.to_string())?;
    let cells: Vec<&Value> = match (doc.get("cells"), doc.get("worksheets")) {
        (Some(Value::Array(c)), _) => c.iter().collect(),
        (_, Some(Value::Array(w))) => w
            .iter()
            .filter_map(|s| s.get("cells")?.as_array())
            .flatten()
            .collect(),
        _ => return Err("no cells".into()),
    };
    let mut out = String::new();
    for (i, c) in cells.iter().enumerate() {
        let kind = c.get("cell_type").and_then(Value::as_str).unwrap_or("raw");
        out.push_str(&format!("== Cell {} ({kind}) ==\n", i + 1));
        let src = c.get("source").or_else(|| c.get("input"));
        out.push_str(&line(&joined(src)));
        if kind != "code" {
            continue;
        }
        let shown: Vec<String> = c
            .get("outputs")
            .and_then(Value::as_array)
            .map(|o| o.iter().filter(|o| !o.is_null()).map(output).collect())
            .unwrap_or_default();
        if !shown.is_empty() {
            out.push_str("-- Output --\n");
            out.push_str(&cut(shown.concat()));
        }
    }
    Ok((out, cells.len()))
}

#[cfg(test)]
mod tests {
    #[test]
    fn cells_in_order() {
        let nb = r##"{"cells":[{"cell_type":"markdown","source":["# Title"]},{"cell_type":"code","source":"print(1)","outputs":[{"output_type":"stream","text":["1\n"]},null]}]}"##;
        let (text, n) = super::render(nb).unwrap();
        assert_eq!(n, 2);
        assert_eq!(
            text,
            "== Cell 1 (markdown) ==\n# Title\n== Cell 2 (code) ==\nprint(1)\n-- Output --\n1\n"
        );
    }
}
