//! JSON in, JSON out. The user interface calls these through `apps/ui/src/core.ts`.

use chrono::NaiveDate;
use serde::{Serialize, de::DeserializeOwned};
use uuid::Uuid;
use wasm_bindgen::prelude::*;

use crate::{Edit, Event, Occurrence, Scope};

fn read<T: DeserializeOwned>(json: &str) -> Result<T, JsError> {
    serde_json::from_str(json).map_err(|_| JsError::new("invalid input"))
}
fn write(value: &impl Serialize) -> Result<String, JsError> {
    serde_json::to_string(value).map_err(|_| JsError::new("invalid output"))
}
fn day(text: &str) -> Result<NaiveDate, JsError> {
    text.parse().map_err(|_| JsError::new("invalid day"))
}

#[derive(Serialize)]
struct Expanded {
    occurrences: Vec<Occurrence>,
    failed: Vec<Uuid>,
}

/// One unreadable event must not hide the others, so it is reported in `failed`.
#[wasm_bindgen]
pub fn expand(events: &str, from: &str, to: &str, view_tz: &str) -> Result<String, JsError> {
    let (from, to) = (day(from)?, day(to)?);
    let mut out = Expanded { occurrences: vec![], failed: vec![] };
    for event in read::<Vec<Event>>(events)? {
        match crate::expand(&event, from, to, view_tz) {
            Ok(found) => out.occurrences.extend(found),
            Err(_) => out.failed.push(event.id),
        }
    }
    write(&out)
}

#[wasm_bindgen]
pub fn create(edit: &str, id: &str) -> Result<String, JsError> {
    write(&crate::create(read::<Edit>(edit)?, id.parse()?)?)
}

#[wasm_bindgen]
pub fn change(event: &str, original: Option<String>, scope: &str, edit: &str, new_id: &str) -> Result<String, JsError> {
    let scope: Scope = read(&format!("\"{scope}\""))?;
    write(&crate::change(&read::<Event>(event)?, original.as_deref(), scope, read(edit)?, new_id.parse()?)?)
}

#[wasm_bindgen]
pub fn remove(event: &str, original: Option<String>, scope: &str) -> Result<String, JsError> {
    let scope: Scope = read(&format!("\"{scope}\""))?;
    write(&crate::remove(&read::<Event>(event)?, original.as_deref(), scope)?)
}

/// Each side is an event or `null`.
#[wasm_bindgen]
pub fn merge(base: &str, mine: &str, theirs: &str) -> Result<String, JsError> {
    let (base, mine, theirs): (Option<Event>, Option<Event>, Option<Event>) = (read(base)?, read(mine)?, read(theirs)?);
    write(&crate::merge(base.as_ref(), mine.as_ref(), theirs.as_ref()))
}
