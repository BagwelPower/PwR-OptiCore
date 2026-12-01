//! Every `@tr("...")` string in the UI must have a non-empty Turkish
//! translation, and the catalog must not keep stale entries.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

fn manifest_dir() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn ui_strings() -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for entry in std::fs::read_dir(manifest_dir().join("ui")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|e| e == "slint") {
            let src = std::fs::read_to_string(&path).unwrap();
            for chunk in src.split("@tr(\"").skip(1) {
                let end = chunk.find('"').expect("unterminated @tr string");
                out.insert(chunk[..end].to_owned());
            }
        }
    }
    out
}

fn po_entries(lang: &str) -> BTreeMap<String, String> {
    let path = manifest_dir()
        .join("lang")
        .join(lang)
        .join("LC_MESSAGES")
        .join("opticore-app.po");
    let src = std::fs::read_to_string(path).unwrap();
    let unquote = |s: &str| s.trim().trim_matches('"').to_owned();
    let mut map = BTreeMap::new();
    let mut id: Option<String> = None;
    for line in src.lines() {
        if let Some(rest) = line.strip_prefix("msgid ") {
            id = Some(unquote(rest));
        } else if let Some(rest) = line.strip_prefix("msgstr ")
            && let Some(id) = id.take().filter(|i| !i.is_empty())
        {
            map.insert(id, unquote(rest));
        }
    }
    map
}

#[test]
fn turkish_catalog_matches_ui() {
    let ui = ui_strings();
    let po = po_entries("tr");
    assert!(!ui.is_empty());

    let missing: Vec<_> = ui
        .iter()
        .filter(|s| po.get(*s).is_none_or(|t| t.is_empty()))
        .collect();
    assert!(missing.is_empty(), "untranslated UI strings: {missing:#?}");

    let stale: Vec<_> = po.keys().filter(|k| !ui.contains(*k)).collect();
    assert!(stale.is_empty(), "stale .po entries: {stale:#?}");
}
