//! What the server writes to people. One file in `locales` for each language; a new one only has to be named here.

use std::collections::HashMap;
use std::sync::LazyLock;

use chrono::{DateTime, Datelike, NaiveDateTime, Utc};
use domain::Lang;
use serde::Deserialize;

const FILES: [(&str, &str); 2] = [("de", include_str!("../locales/de.json")), ("en", include_str!("../locales/en.json"))];
const FALLBACK: &str = "en";

/// Subject and first sentence.
pub(crate) type Pair = [String; 2];

/// Every language has to have every text, or the tests fail.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Words {
    weekdays: [String; 7],
    months: [String; 12],
    day: String,
    same_day: String,
    several_days: String,
    pub hello: String,
    pub event: String,
    pub when: String,
    #[serde(rename = "where")]
    pub place_name: String,
    pub reason: String,
    pub guest: String,
    pub companions: String,
    /// Behind a place.
    pub from_guest: String,
    pub message: String,
    pub via: String,
    pub change: String,
    pub guest_foot: String,
    pub companion_foot: String,
    pub confirmed: Pair,
    /// To someone the guest brings.
    pub invited_along: Pair,
    /// The guest does not bring them any more.
    pub uninvited: Pair,
    /// It was settled, and now another time waits for a yes.
    pub reopened: Pair,
    pub moved: Pair,
    pub place: Pair,
    /// Someone else of the team has it now.
    pub handed: Pair,
    /// Someone else is there too.
    pub joined: Pair,
    pub requested: Pair,
    pub declined: Pair,
    pub cancelled: Pair,
    pub reminder: Pair,
    pub bookings: String,
    pub host_foot: String,
    pub new_request: Pair,
    pub other_request: Pair,
    pub new_booking: Pair,
    pub guest_moved: Pair,
    pub guest_brings: Pair,
    pub guest_cancelled: Pair,
    pub guest_wrote: Pair,
    pub passed_on: Pair,
    pub team_gave: Pair,
    pub team_passed: Pair,
    pub team_accepted: Pair,
    pub team_declined: Pair,
    pub team_cancelled: Pair,
    pub team_moved: Pair,
    /// Come after what the team did.
    pub in_calendar: String,
    pub not_in_calendar: String,
    /// The others do it without them.
    pub team_freed: Pair,
    pub mate_joined: Pair,
    pub mate_left: Pair,
    pub with: String,
    pub beside: String,
    pub team: String,
    pub declined_but_kept: String,
    pub invited: Pair,
    pub see_invitation: String,
    pub invited_foot: String,
    pub sign_in: Pair,
    pub sign_in_now: String,
    pub sign_in_foot: String,
    pub plan_soon: Pair,
    pub plan_over: Pair,
    pub team_soon: Pair,
    pub team_over: Pair,
    pub paused_offers: String,
    pub paused_copies: String,
    pub see_plan: String,
    pub plan_foot: String,
    pub team_foot: String,
    /// The title of a copy that shows no other. It must not be empty.
    pub busy: String,
}

static ALL: LazyLock<HashMap<&str, Words>> = LazyLock::new(|| FILES.into_iter().map(|(lang, text)| (lang, serde_json::from_str(text).expect("tested"))).collect());

/// The closest there is: `pt-BR`, else `pt`, else English.
pub(crate) fn words(lang: &Lang) -> &'static Words {
    let tag = lang.as_str();
    ALL.get(tag).or_else(|| ALL.get(tag.split('-').next()?)).unwrap_or_else(|| &ALL[FALLBACK])
}

/// Whether it is the title of a copy in any language.
pub(crate) fn says_busy(title: &str) -> bool {
    ALL.values().any(|words| words.busy == title)
}

/// Puts values in place of `{names}`. What is in a value is never looked at again.
pub(crate) fn fill(text: &str, values: &[(&str, &str)]) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('{') {
        out.push_str(before);
        let Some((name, behind)) = after.split_once('}') else { break };
        out.push_str(values.iter().find(|(known, _)| *known == name).map_or("", |(_, value)| value));
        rest = behind;
    }
    out.push_str(rest);
    out
}

impl Words {
    fn day(&self, at: NaiveDateTime) -> String {
        let (day, year) = (at.day().to_string(), at.year().to_string());
        fill(&self.day, &[("weekday", &self.weekdays[at.weekday().num_days_from_monday() as usize]), ("day", &day), ("month", &self.months[at.month0() as usize]), ("year", &year)])
    }

    /// For example "Mittwoch, 6. Januar 2027".
    pub fn date(&self, at: DateTime<Utc>, tz: &str) -> String {
        self.day(domain::wall_clock(at, tz).0)
    }

    /// For example "Mittwoch, 6. Januar 2027, 10:00 bis 11:00 Uhr (Europe/Berlin)".
    pub fn time(&self, start: DateTime<Utc>, end: DateTime<Utc>, tz: &str) -> String {
        let ((start, zone), (end, _)) = (domain::wall_clock(start, tz), domain::wall_clock(end, tz));
        let clock = |at: NaiveDateTime| at.format("%H:%M").to_string();
        let pattern = if start.date() == end.date() { &self.same_day } else { &self.several_days };
        fill(pattern, &[("day", &self.day(start)), ("start", &clock(start)), ("lastDay", &self.day(end)), ("end", &clock(end)), ("zone", &zone.replace('_', " "))])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lang(tag: &str) -> Lang {
        serde_json::from_value(serde_json::json!(tag)).unwrap()
    }

    #[test]
    fn every_language_has_every_text_with_the_same_gaps() {
        let gaps = |text: &str| {
            let mut found: Vec<_> = text.split('{').skip(1).filter_map(|rest| rest.split('}').next().map(str::to_owned)).collect();
            found.sort();
            found
        };
        let read = |text: &str| serde_json::from_str::<serde_json::Value>(text).unwrap();
        let model = read(FILES[0].1);
        for (name, file) in FILES {
            serde_json::from_str::<Words>(file).unwrap_or_else(|error| panic!("{name}: {error}"));
            for (key, text) in read(file).as_object().unwrap() {
                assert_eq!(gaps(&text.to_string()), gaps(&model[key].to_string()), "{name}: {key}");
            }
        }
    }

    #[test]
    fn says_when_it_is() {
        let utc = |text: &str| text.parse::<DateTime<Utc>>().unwrap();
        let (start, end) = (utc("2027-01-06T09:00:00Z"), utc("2027-01-06T10:00:00Z"));
        assert_eq!(words(&lang("de")).time(start, end, "Europe/Berlin"), "Mittwoch, 6. Januar 2027, 10:00 bis 11:00 Uhr (Europe/Berlin)");
        assert_eq!(words(&lang("en-GB")).time(start, end, "America/New_York"), "Wednesday, 6 January 2027, 04:00 to 05:00 (America/New York)");
        assert_eq!(words(&lang("xx")).time(start, utc("2027-01-07T10:00:00Z"), "UTC"), "Wednesday, 6 January 2027, 09:00 to Thursday, 7 January 2027, 10:00 (UTC)");
    }

    #[test]
    fn a_name_cannot_ask_for_more() {
        assert_eq!(fill("{a} und {b}", &[("a", "{b}"), ("b", "x")]), "{b} und x");
    }
}
