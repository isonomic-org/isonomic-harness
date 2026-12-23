// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Shared by the schema tests: the JSON Schema joined into one document,
//! and the committed fixture files.
#![allow(dead_code)]

use serde_json::Value;

/// `root` with every part's `$defs` copied into its own `$defs`, and every
/// `$ref` of the form `<file>#/$defs/<name>`, where `<file>` is the root
/// or a part, rewritten to `#/$defs/<name>`. Panics when a part is not
/// JSON, has no `$defs`, or defines a name already defined.
pub fn bundle(root: &str, parts: &[(&str, &str)]) -> Value {
    let mut out: Value = serde_json::from_str(root).expect("the root is JSON");
    for (file, text) in parts {
        let part: Value = serde_json::from_str(text).unwrap_or_else(|e| panic!("{file}: {e}"));
        let defs = part["$defs"].as_object();
        for (name, def) in defs.unwrap_or_else(|| panic!("{file}: no $defs")) {
            let into = out["$defs"].as_object_mut().expect("the root has $defs");
            let old = into.insert(name.clone(), def.clone());
            assert!(old.is_none(), "{name} is defined twice ({file})");
        }
    }
    let mut files: Vec<&str> = parts.iter().map(|(file, _)| *file).collect();
    files.push(harness_core::SCHEMA_ROOT);
    local(&mut out, &files);
    out
}

fn local(v: &mut Value, files: &[&str]) {
    match v {
        Value::Object(map) => {
            for (key, x) in map.iter_mut() {
                match x {
                    Value::String(r) if key == "$ref" => {
                        if let Some((file, rest)) = r.split_once('#') {
                            if files.contains(&file) {
                                *r = format!("#{rest}");
                            }
                        }
                    }
                    _ => local(x, files),
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|x| local(x, files)),
        _ => {}
    }
}

/// Every `$ref` value in `v`, in document order.
pub fn refs(v: &Value) -> Vec<String> {
    let mut out = Vec::new();
    collect(v, &mut out);
    out
}

fn collect(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::Object(map) => {
            for (key, x) in map {
                match x.as_str() {
                    Some(r) if key == "$ref" => out.push(r.to_owned()),
                    _ => collect(x, out),
                }
            }
        }
        Value::Array(items) => items.iter().for_each(|x| collect(x, out)),
        _ => {}
    }
}

/// Every committed fixture file, as (file name, text), by name.
pub fn committed() -> Vec<(String, String)> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    let mut out = Vec::new();
    for entry in std::fs::read_dir(&dir).expect("the fixtures folder") {
        let path = entry.expect("an entry").path();
        if path.extension().is_some_and(|e| e == "jsonl") {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            out.push((name, std::fs::read_to_string(&path).expect("a fixture")));
        }
    }
    out.sort();
    assert!(!out.is_empty(), "no fixture found in {}", dir.display());
    out
}
