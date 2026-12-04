//! `settings.json` beside the exe: one object per page, so each page keeps
//! its own choices. Written straight away on every change - the file is tiny.

use std::sync::{Mutex, OnceLock};

use serde_json::{Map, Value};

use super::paths::settings_path;

fn store() -> &'static Mutex<Map<String, Value>> {
    static STORE: OnceLock<Mutex<Map<String, Value>>> = OnceLock::new();
    STORE.get_or_init(|| {
        let map = std::fs::read_to_string(settings_path())
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .and_then(|v| match v {
                Value::Object(map) => Some(map),
                _ => None,
            })
            .unwrap_or_default();
        Mutex::new(map)
    })
}

fn lock() -> std::sync::MutexGuard<'static, Map<String, Value>> {
    store().lock().unwrap_or_else(|e| e.into_inner())
}

pub fn get(page: &str, key: &str) -> Option<Value> {
    lock().get(page).and_then(|ns| ns.get(key)).cloned()
}

pub fn get_str(page: &str, key: &str) -> Option<String> {
    get(page, key).and_then(|v| v.as_str().map(str::to_owned))
}

pub fn get_bool(page: &str, key: &str, default: bool) -> bool {
    get(page, key).and_then(|v| v.as_bool()).unwrap_or(default)
}

pub fn get_u64(page: &str, key: &str, default: u64) -> u64 {
    get(page, key).and_then(|v| v.as_u64()).unwrap_or(default)
}

/// Writes the file. A failed save is not worth an error - the choice still
/// holds for this run.
fn save(map: &Map<String, Value>) {
    if let Ok(text) = serde_json::to_string_pretty(map) {
        let path = settings_path();
        let tmp = path.with_extension("json.part");

        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }
}

/// Sets one value and saves the file.
pub fn set(page: &str, key: &str, value: impl Into<Value>) {
    let mut map = lock();
    let ns = map
        .entry(page.to_owned())
        .or_insert_with(|| Value::Object(Map::new()));

    if !ns.is_object() {
        *ns = Value::Object(Map::new());
    }

    if let Value::Object(ns) = ns {
        ns.insert(key.to_owned(), value.into());
    }

    save(&map);
}

pub fn remove(page: &str, key: &str) {
    let mut map = lock();
    let removed = map
        .get_mut(page)
        .and_then(|ns| ns.as_object_mut())
        .and_then(|ns| ns.remove(key));

    if removed.is_some() {
        save(&map);
    }
}
