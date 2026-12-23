use chrono::{DateTime, NaiveDateTime, Offset, TimeDelta, TimeZone, Utc};
use chrono_tz::Tz;
use rrule::RRuleSet;
use wasm_bindgen::prelude::*;

const ICAL: &str = "%Y%m%dT%H%M%S";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Occurrence {
    pub start_utc_ms: i64,
    pub end_utc_ms: i64,
}

/// Expands in local time as if it were UTC and converts each result afterwards,
/// so daylight saving changes cannot drop or shift an occurrence inside the library.
pub fn expand(
    rule: &str,
    start_local: &str,
    tz: &str,
    duration_min: u32,
    from_utc_ms: i64,
    to_utc_ms: i64,
) -> Result<Vec<Occurrence>, String> {
    let tz: Tz = tz.parse().map_err(|_| format!("unknown time zone: {tz}"))?;
    let start = NaiveDateTime::parse_from_str(start_local, "%Y-%m-%dT%H:%M").map_err(|e| e.to_string())?;
    let rule = until_to_local(rule, tz)?;
    let set: RRuleSet = format!("DTSTART:{}Z\nRRULE:{rule}", start.format(ICAL))
        .parse()
        .map_err(|e: rrule::RRuleError| e.to_string())?;
    let length = i64::from(duration_min) * 60_000;

    Ok(set
        .into_iter()
        .map(|floating| to_utc(floating.naive_utc(), tz).timestamp_millis())
        .take_while(|start| *start < to_utc_ms)
        .filter(|start| start + length > from_utc_ms)
        .map(|start| Occurrence { start_utc_ms: start, end_utc_ms: start + length })
        .collect())
}

fn to_utc(local: NaiveDateTime, tz: Tz) -> DateTime<Utc> {
    if let Some(found) = tz.from_local_datetime(&local).earliest() {
        return found.to_utc();
    }
    // RFC 5545: a time inside the gap uses the offset from before the gap.
    let before = tz.offset_from_utc_datetime(&(local - TimeDelta::hours(24)));
    (local - before.fix()).and_utc()
}

fn until_to_local(rule: &str, tz: Tz) -> Result<String, String> {
    let parts: Result<Vec<String>, String> = rule
        .split(';')
        .map(|part| match part.strip_prefix("UNTIL=") {
            Some(value) if value.ends_with('Z') => {
                let utc = NaiveDateTime::parse_from_str(value, "%Y%m%dT%H%M%SZ").map_err(|e| e.to_string())?;
                Ok(format!("UNTIL={}Z", tz.from_utc_datetime(&utc).naive_local().format(ICAL)))
            }
            Some(value) if value.len() == 8 => Ok(format!("UNTIL={value}T235959Z")),
            Some(value) => Ok(format!("UNTIL={value}Z")),
            None => Ok(part.to_owned()),
        })
        .collect();
    Ok(parts?.join(";"))
}

#[wasm_bindgen]
pub fn expand_json(
    rule: &str,
    start_local: &str,
    tz: &str,
    duration_min: u32,
    from_utc_ms: f64,
    to_utc_ms: f64,
) -> Result<String, JsValue> {
    let found = expand(rule, start_local, tz, duration_min, from_utc_ms as i64, to_utc_ms as i64)
        .map_err(|e| JsValue::from_str(&e))?;
    let items: Vec<String> =
        found.iter().map(|o| format!(r#"{{"start":{},"end":{}}}"#, o.start_utc_ms, o.end_utc_ms)).collect();
    Ok(format!("[{}]", items.join(",")))
}
