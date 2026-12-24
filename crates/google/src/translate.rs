//! Google's events as iCalendar and back. A series and its changed dates are one text.

use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};
use chrono_tz::Tz;
use domain::{CALL, COPY, Component, Property, parse};
use serde_json::{Map, Value, json};

const TIME: &str = "%Y%m%dT%H%M%S";
const DAY: &str = "%Y%m%d";
const LOCAL: &str = "%Y-%m-%dT%H:%M:%S";
/// Where a copy keeps its mark at Google.
const MARK: &str = "trindayCopy";
/// The colours of the app and those that events can have at Google. Only copies are sent with theirs.
const COLORS: [(&str, &str); 8] = [("blue", "9"), ("green", "10"), ("orange", "6"), ("purple", "3"), ("red", "11"), ("teal", "7"), ("pink", "4"), ("gray", "8")];
/// All reminders of an event with some that Google does not take.
const REMINDERS: &str = "trindayReminders";
pub const CONFERENCE: &str = "conferenceData";
/// Secondary calendars have such an address, and nobody knows it as a person.
const GROUP: &str = "@group.calendar.google.com";

/// What events leave out because it is the same for the whole calendar.
#[derive(Clone, Default)]
pub struct Extra {
    /// The main address of the account, in lower case.
    pub me: String,
    /// The calendar with that address, where the user is meant wherever Google says so.
    pub main: bool,
    /// Minutes before the start.
    pub reminders: Vec<i64>,
}

/// What to send so that an event says the same as a new text.
#[derive(Debug, Default, PartialEq)]
pub struct Changes {
    /// For the event or the whole series.
    pub event: Map<String, Value>,
    /// For single dates, by their original start as Google writes it.
    pub dates: Vec<(String, Map<String, Value>)>,
    /// Ids of changed dates that the new text no longer has.
    pub left: Vec<String>,
    /// Guests have to know about it.
    pub tell: bool,
}

fn escape(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    for c in text.replace("\r\n", "\n").chars() {
        match c {
            '\\' | ';' | ',' => plain.extend(['\\', c]),
            '\n' | '\r' => plain.push_str("\\n"),
            c if c.is_control() => {}
            c => plain.push(c),
        }
    }
    plain
}

/// For a parameter in quotes.
fn quoted(text: &str) -> String {
    text.chars().filter(|c| !c.is_control() && *c != '"').collect()
}

fn string<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or_default()
}

/// Who is meant. People are invited by other addresses of theirs, and a calendar of a group stands for the user.
fn mail(person: &Value, extra: &Extra) -> String {
    let mail = string(person, "email").to_lowercase();
    if person["self"] == true && (extra.main || mail.ends_with(GROUP)) { extra.me.clone() } else { mail }
}

/// What Google takes as reminders: up to four weeks before the start, and no more than five.
fn taken(minutes: &[i64]) -> Vec<i64> {
    minutes.iter().copied().filter(|minutes| (0..=40_320).contains(minutes)).take(5).collect()
}

fn reminders(item: &Value, extra: &Extra) -> Vec<i64> {
    let own = item["reminders"]["overrides"].as_array().into_iter().flatten().filter_map(|one| one["minutes"].as_i64());
    let mut minutes = if item["reminders"]["useDefault"] == true { extra.reminders.clone() } else { own.collect() };
    minutes.sort_unstable();
    minutes.dedup();
    let all = item["extendedProperties"]["private"][REMINDERS].as_str().unwrap_or_default();
    let all: Vec<i64> = all.split(',').filter_map(|one| one.parse().ok()).collect();
    // They count until someone changes the others at Google.
    if !all.is_empty() && taken(&all) == minutes { all } else { minutes }
}

/// Parameters and value of a start or an end.
fn moment(value: &Value) -> Option<String> {
    if let Some(day) = value["date"].as_str() {
        return Some(format!(";VALUE=DATE:{}", NaiveDate::parse_from_str(day, "%Y-%m-%d").ok()?.format(DAY)));
    }
    let time = DateTime::parse_from_rfc3339(value["dateTime"].as_str()?).ok()?;
    let zone = value["timeZone"].as_str().and_then(|name| name.parse::<Tz>().ok()).filter(|zone| *zone != Tz::UTC && *zone != Tz::Etc__UTC);
    Some(match zone {
        Some(zone) => format!(";TZID={}:{}", zone.name(), time.with_timezone(&zone).format(TIME)),
        None => format!(":{}Z", time.with_timezone(&Utc).format(TIME)),
    })
}

/// The event in iCalendar. `items` are a series with its changed dates, or a single event. `None` for what is no event to show.
pub fn text(items: &[Value], name: &str, extra: &Extra) -> Option<String> {
    let mut out = String::from("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Trinday//Google//EN\r\n");
    let mut sorted: Vec<_> = items.iter().filter(|item| !["workingLocation", "birthday"].contains(&string(item, "eventType"))).collect();
    // Google promises no order, and the same event must always give the same text.
    sorted.sort_by_key(|item| (item["recurringEventId"].is_string(), string(item, "id").to_owned()));
    for item in sorted {
        date(&mut out, item, name, extra)?;
    }
    out.push_str("END:VCALENDAR\r\n");
    Some(out)
}

fn date(out: &mut String, item: &Value, name: &str, extra: &Extra) -> Option<()> {
    let mut add = |line: String| {
        out.push_str(&line);
        out.push_str("\r\n");
    };
    let single = item["recurringEventId"].is_string();
    add("BEGIN:VEVENT".into());
    add(format!("UID:{}", escape(name)));
    let updated = DateTime::parse_from_rfc3339(string(item, "updated")).map_or(DateTime::UNIX_EPOCH, |time| time.with_timezone(&Utc));
    add(format!("DTSTAMP:{}Z", updated.format(TIME)));
    if single {
        add(format!("RECURRENCE-ID{}", moment(&item["originalStartTime"])?));
    }
    if item["status"] == "cancelled" {
        // Google leaves out everything else.
        if single {
            add(format!("DTSTART{}", moment(&item["originalStartTime"])?));
        }
        add("STATUS:CANCELLED".into());
        add("END:VEVENT".into());
        return Some(());
    }
    add(format!("DTSTART{}", moment(&item["start"])?));
    if item["endTimeUnspecified"] != true && item["end"] != item["start"] {
        add(format!("DTEND{}", moment(&item["end"])?));
    }
    for line in item["recurrence"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        if ["RRULE", "RDATE", "EXDATE"].iter().any(|kind| line.starts_with(kind)) && !line.contains(['\r', '\n']) {
            add(line.to_owned());
        }
    }
    if let Some(mark) = item["extendedProperties"]["private"][MARK].as_str().filter(|_| !single) {
        add(format!("{COPY}:{}", quoted(mark)));
        if let Some((color, _)) = COLORS.iter().find(|(_, id)| *id == string(item, "colorId")) {
            add(format!("COLOR:{color}"));
        }
    }
    let place = [string(item, "location"), string(item, "hangoutLink")].into_iter().find(|place| !place.is_empty()).unwrap_or_default();
    // Google makes it in its own time.
    if place.is_empty() && !single && item["conferenceData"]["createRequest"]["status"]["statusCode"] == "pending" {
        add(format!("{CALL}:meet"));
    }
    let guests: Vec<_> = item["attendees"].as_array().into_iter().flatten().filter(|guest| guest["resource"] != true).collect();
    if !guests.is_empty() {
        let organizer = &item["organizer"];
        // In a shared calendar its owner invites, whoever of those who may write there does it.
        let host = if organizer["self"] == true { extra.me.clone() } else { mail(organizer, extra) };
        add(format!("ORGANIZER;CN=\"{}\":mailto:{host}", quoted(string(organizer, "displayName"))));
        for guest in &guests {
            let answer = match string(guest, "responseStatus") {
                "accepted" => "ACCEPTED",
                "tentative" => "TENTATIVE",
                "declined" => "DECLINED",
                _ => "NEEDS-ACTION",
            };
            let role = if guest["optional"] == true { "OPT-PARTICIPANT" } else { "REQ-PARTICIPANT" };
            add(format!("ATTENDEE;CN=\"{}\";ROLE={role};PARTSTAT={answer}:mailto:{}", quoted(string(guest, "displayName")), mail(guest, extra)));
        }
    }
    add(format!("SUMMARY:{}", escape(string(item, "summary"))));
    // Shown as the place when there is no other, so people can join from here.
    for (kind, text) in [("LOCATION", place), ("DESCRIPTION", string(item, "description"))] {
        if !text.is_empty() {
            add(format!("{kind}:{}", escape(text)));
        }
    }
    add(format!("TRANSP:{}", if item["transparency"] == "transparent" { "TRANSPARENT" } else { "OPAQUE" }));
    if ["private", "confidential"].contains(&string(item, "visibility")) {
        add("CLASS:PRIVATE".into());
    }
    for minutes in reminders(item, extra) {
        let sign = if minutes > 0 { "-" } else { "" };
        add(format!("BEGIN:VALARM\r\nACTION:DISPLAY\r\nDESCRIPTION:-\r\nTRIGGER:{sign}PT{}M\r\nEND:VALARM", minutes.abs()));
    }
    add("END:VEVENT".into());
    Some(())
}

/// A start or an end as Google takes it. The other kind is taken away, or the event would have both.
fn time(property: &Property) -> Option<Value> {
    let value = property.raw().trim();
    if let Ok(day) = NaiveDate::parse_from_str(value, DAY) {
        return Some(json!({ "date": day.format("%Y-%m-%d").to_string(), "dateTime": null, "timeZone": null }));
    }
    let time = NaiveDateTime::parse_from_str(value.trim_end_matches('Z'), TIME).ok()?;
    let zone = if value.ends_with('Z') { "UTC" } else { property.param("TZID")? };
    let end = if zone == "UTC" { "Z" } else { "" };
    Some(json!({ "date": null, "dateTime": format!("{}{end}", time.format(LOCAL)), "timeZone": zone }))
}

fn guests(date: &Component) -> Vec<Value> {
    let guests = date.all("ATTENDEE").filter_map(|guest| {
        let answer = match guest.param("PARTSTAT").unwrap_or_default() {
            "ACCEPTED" => "accepted",
            "TENTATIVE" => "tentative",
            "DECLINED" => "declined",
            _ => "needsAction",
        };
        let optional = guest.param("ROLE").is_some_and(|role| role == "OPT-PARTICIPANT" || role == "NON-PARTICIPANT");
        Some(json!({ "email": guest.mail()?, "displayName": guest.param("CN").unwrap_or_default(), "optional": optional, "responseStatus": answer }))
    });
    let mut guests: Vec<_> = guests.collect();
    guests.sort_by_key(|guest| string(guest, "email").to_owned());
    guests
}

/// Everything the app knows about one date, in the words of Google.
fn fields(date: &Component) -> Option<Map<String, Value>> {
    let start = time(date.get("DTSTART")?)?;
    let end = date.get("DTEND").map_or(Some(start.clone()), time)?;
    let text = |name: &str| date.get(name).map(Property::text).unwrap_or_default();
    let minutes = |alarm: &Component| {
        let (sign, value) = alarm.value("TRIGGER")?.trim().split_once("PT")?;
        let minutes = value.strip_suffix('M')?.parse::<i64>().ok()?;
        Some(if sign == "-" { minutes } else { -minutes })
    };
    let mut reminders: Vec<_> = date.parts("VALARM").filter_map(minutes).collect();
    reminders.sort_unstable();
    reminders.dedup();
    let taken = taken(&reminders);
    let all = (taken != reminders).then(|| reminders.iter().map(i64::to_string).collect::<Vec<_>>().join(","));
    let overrides: Vec<_> = taken.iter().map(|minutes| json!({ "method": "popup", "minutes": minutes })).collect();
    let mut fields = Map::new();
    let mut set = |name: &str, value: Value| fields.insert(name.into(), value);
    set("summary", text("SUMMARY").into());
    set("location", text("LOCATION").into());
    set("description", text("DESCRIPTION").into());
    set("start", start);
    set("end", end);
    set("transparency", if date.is("TRANSP", "TRANSPARENT") { "transparent" } else { "opaque" }.into());
    set("visibility", if date.get("CLASS").is_some_and(|class| !class.raw().trim().eq_ignore_ascii_case("PUBLIC")) { "private" } else { "default" }.into());
    set("reminders", json!({ "useDefault": false, "overrides": overrides }));
    set("attendees", guests(date).into());
    // Empty takes it away.
    let mut private = json!({ REMINDERS: all });
    if date.get("RECURRENCE-ID").is_none() {
        let lines = ["RRULE", "RDATE", "EXDATE"].iter().flat_map(|kind| date.all(kind)).map(Property::line);
        set("call", date.value(CALL).unwrap_or_default().into());
        set("recurrence", lines.collect::<Vec<_>>().into());
        if let Some(mark) = date.value(COPY) {
            private[MARK] = mark.into();
            let color = date.value("COLOR").and_then(|color| COLORS.iter().find(|(name, _)| *name == color.trim()));
            set("colorId", color.map(|(_, id)| *id).into());
        }
    }
    set("extendedProperties", json!({ "private": private }));
    Some(fields)
}

/// Only what differs. Google keeps the rest, also what the app knows nothing about.
fn differing(was: &Map<String, Value>, is: Map<String, Value>) -> Map<String, Value> {
    is.into_iter().filter(|(name, value)| was.get(name) != Some(value)).collect()
}

/// Keeps what Google knows about a guest, like a comment, and everyone the app does not show, like rooms.
fn with_known(changed: &mut Map<String, Value>, item: &Value, extra: &Extra) {
    if let Some(reminders) = changed.get_mut("reminders") {
        let by_mail = |minutes: &Value| item["reminders"]["overrides"].as_array().into_iter().flatten().any(|one| one["method"] == "email" && one["minutes"] == *minutes);
        for one in reminders["overrides"].as_array_mut().into_iter().flatten() {
            if by_mail(&one["minutes"]) {
                one["method"] = "email".into();
            }
        }
    }
    let Some(Value::Array(wanted)) = changed.get_mut("attendees") else { return };
    let empty = vec![];
    let known = item["attendees"].as_array().unwrap_or(&empty);
    let named = |mail: &str| wanted.iter().any(|guest| string(guest, "email").eq_ignore_ascii_case(mail));
    let mut kept: Vec<_> = known.iter().filter(|guest| guest["resource"] == true || guest["self"] == true && string(guest, "email").ends_with(GROUP) && !named(&extra.me)).cloned().collect();
    for guest in wanted.drain(..) {
        let address = string(&guest, "email").to_owned();
        match known.iter().find(|known| known["resource"] != true && mail(known, extra).eq_ignore_ascii_case(&address)) {
            Some(known) => {
                let mut known = known.clone();
                if guest["optional"] != (known["optional"] == true) {
                    known["optional"] = guest["optional"].clone();
                }
                known["responseStatus"] = guest["responseStatus"].clone();
                kept.push(known);
            }
            // Elsewhere the calendar itself invites. The user as a guest would get the event a second time.
            None if !extra.main && address.eq_ignore_ascii_case(&extra.me) => {}
            None => kept.push(guest),
        }
    }
    if kept.len() == known.len() && kept.iter().all(|guest| known.contains(guest)) {
        changed.remove("attendees");
    } else {
        *wanted = kept;
    }
}

/// Guests need not know about what is only for the user.
fn matters(changed: &Map<String, Value>) -> bool {
    changed.keys().any(|name| !["reminders", "transparency", "visibility", "extendedProperties"].contains(&name.as_str()))
}

/// What to send so that Google says the same as `new`. Without `items` for a new event.
/// `None` for a text that is no event.
pub fn changes(items: &[Value], name: &str, extra: &Extra, new: &str) -> Option<Changes> {
    let new = parse(new)?;
    let old = if items.is_empty() { None } else { Some(parse(&text(items, name, extra)?)?) };
    let master = |calendar: &Component| calendar.parts("VEVENT").find(|date| date.get("RECURRENCE-ID").is_none()).and_then(fields);
    let is = master(&new)?;
    let was = match &old {
        Some(old) => master(old)?,
        None => Map::new(),
    };
    let item = items.iter().find(|item| !item["recurringEventId"].is_string()).unwrap_or(&Value::Null);
    let mut event = differing(&was, is.clone());
    // A link that only stands in for the place is not one.
    if event.get("location").is_some_and(|place| place == &item["hangoutLink"] && !place.is_null()) {
        event.remove("location");
    }
    let call = event.remove("call").is_some_and(|call| call == "meet");
    let link = string(item, "hangoutLink");
    if call && link.is_empty() {
        // The same name twice counts as one request, so another attempt makes no second call.
        let request: String = name.chars().chain(string(item, "etag").chars()).filter(char::is_ascii_alphanumeric).collect();
        event.insert(CONFERENCE.into(), json!({ "createRequest": { "requestId": request, "conferenceSolutionKey": { "type": "hangoutsMeet" } } }));
    } else if !call && !link.is_empty() && string(item, "location").is_empty() && event.get("location").is_some_and(|place| place == "") {
        // It stood in for the place, and the user took it away.
        event.insert(CONFERENCE.into(), Value::Null);
    }
    with_known(&mut event, item, extra);
    if items.is_empty() {
        event.retain(|_, value| !(value.is_null() || value == "" || value.as_array().is_some_and(Vec::is_empty)));
        for name in ["start", "end"] {
            event[name].as_object_mut()?.retain(|_, value| !value.is_null());
        }
        let private = event["extendedProperties"]["private"].as_object_mut()?;
        private.retain(|_, value| !value.is_null());
        if private.is_empty() {
            event.remove("extendedProperties");
        }
    }

    let key = |date: &Component| time(date.get("RECURRENCE-ID")?);
    let mut dates = vec![];
    for date in new.parts("VEVENT").filter(|date| date.get("RECURRENCE-ID").is_some() && !date.is("STATUS", "CANCELLED")) {
        let original = key(date)?;
        let before = old.as_ref().and_then(|old| old.parts("VEVENT").find(|date| key(date).as_ref() == Some(&original)));
        let revived = before.is_some_and(|before| before.is("STATUS", "CANCELLED"));
        // A date without changes so far says what its series says, but at its own time.
        let was = match before.filter(|_| !revived) {
            Some(before) => fields(before)?,
            None => is.iter().filter(|(name, _)| !["start", "end"].contains(&name.as_str())).map(|(name, value)| (name.clone(), value.clone())).collect(),
        };
        let mut changed = differing(&was, fields(date)?);
        let known = items.iter().find(|item| item["recurringEventId"].is_string() && moment(&item["originalStartTime"]) == moment(&start_of(&original)));
        with_known(&mut changed, known.unwrap_or(item), extra);
        if revived {
            changed.insert("status".into(), "confirmed".into());
        }
        if !changed.is_empty() {
            dates.push((instant(&original)?, changed));
        }
    }
    let stays: Vec<_> = new.parts("VEVENT").filter(|date| date.get("RECURRENCE-ID").is_some()).filter_map(|date| start_of(&key(date)?).as_object().cloned()).filter_map(|start| moment(&start.into())).collect();
    let changed = items.iter().filter(|item| item["recurringEventId"].is_string() && item["status"] != "cancelled");
    let left = changed.filter(|item| moment(&item["originalStartTime"]).is_some_and(|start| !stays.contains(&start))).map(|item| string(item, "id").to_owned()).collect();
    let copy = is["extendedProperties"]["private"][MARK].is_string();
    let invited = |fields: &Map<String, Value>| fields.get("attendees").and_then(Value::as_array).is_some_and(|guests| !guests.is_empty());
    let anyone = invited(&was) || invited(&is) || dates.iter().any(|(_, changed)| invited(changed));
    let tell = !copy && anyone && (matters(&event) || dates.iter().any(|(_, changed)| matters(changed)));
    Some(Changes { event, dates, left, tell })
}

/// The moment itself, whatever clock it was written with.
fn instant(original: &Value) -> Option<String> {
    if let Some(day) = original["date"].as_str() {
        return Some(day.to_owned());
    }
    let zone: Tz = string(original, "timeZone").parse().ok()?;
    let time = NaiveDateTime::parse_from_str(string(original, "dateTime").trim_end_matches('Z'), LOCAL).ok()?;
    let time = time.and_local_timezone(zone).earliest()?;
    Some(time.with_timezone(&Utc).format("%Y-%m-%dT%H:%M:%SZ").to_string())
}

fn start_of(original: &Value) -> Value {
    match (original["date"].as_str(), instant(original)) {
        (Some(day), _) => json!({ "date": day }),
        (None, Some(time)) => json!({ "dateTime": time, "timeZone": original["timeZone"] }),
        _ => Value::Null,
    }
}

#[cfg(test)]
mod tests {
    use domain::{Answer, Call, Event, Lock, Owner, Reading, When, read, write};
    use uuid::Uuid;

    use super::*;

    const NAME: &str = "7f1c0f5e-6f0b-4a0e-9a53-0d0c1b2a3f4e";

    fn extra() -> Extra {
        Extra { me: "kim@example.com".into(), main: true, reminders: vec![10] }
    }
    fn owner() -> Owner {
        Owner { tz: "Europe/Berlin".into(), addresses: vec!["kim@example.com".into()], mark: "m".into(), calendars: vec![] }
    }
    fn times(when: &When) -> [String; 2] {
        let When::Timed { start, end, .. } = when else { panic!("no time") };
        [start.to_string(), end.to_string()]
    }
    fn at(time: &str) -> Value {
        json!({ "dateTime": time, "timeZone": "Europe/Berlin" })
    }
    fn plain() -> Value {
        json!({
            "id": "a", "etag": "\"1\"", "status": "confirmed", "updated": "2027-01-01T10:00:00.000Z", "summary": "Besuch, kurz; neu",
            "start": at("2027-01-15T10:00:00+01:00"), "end": at("2027-01-15T11:00:00+01:00"),
            "organizer": { "email": "kim@example.com", "self": true }, "reminders": { "useDefault": true }, "colorId": "4"
        })
    }
    fn series() -> Value {
        let mut series = plain();
        series["recurrence"] = json!(["RRULE:FREQ=WEEKLY"]);
        series
    }
    fn with(mut item: Value, more: Value) -> Value {
        for (name, value) in more.as_object().unwrap() {
            item[name] = value.clone();
        }
        item
    }
    fn event(items: &[Value]) -> Event {
        match read(&text(items, NAME, &extra()).unwrap(), Uuid::nil(), Uuid::nil(), &owner()) {
            Reading::Event(event) => *event,
            Reading::Nothing => panic!("nothing"),
            Reading::Unreadable => panic!("unreadable"),
        }
    }
    /// What goes to Google when the user changes the event.
    fn sent(items: &[Value], change: impl FnOnce(&mut Event)) -> Changes {
        let mut event = event(items);
        change(&mut event);
        let old = text(items, NAME, &extra()).unwrap();
        let new = write(&event, Some(&old), None, &owner(), DateTime::UNIX_EPOCH).unwrap();
        changes(items, NAME, &extra(), &new).unwrap()
    }

    #[test]
    fn an_event_is_read() {
        let event = event(&[plain()]);
        assert_eq!(event.details.title.expose(), "Besuch, kurz; neu");
        assert_eq!(event.details.reminders, [10]);
        assert_eq!(times(&event.details.when), ["2027-01-15 10:00:00", "2027-01-15 11:00:00"]);
        assert_eq!(event.locked, None);
    }

    #[test]
    fn only_what_changed_is_sent() {
        assert_eq!(sent(&[plain()], |_| {}), Changes::default());
        let changed = sent(&[plain()], |event| event.details.title = "Neu".into());
        assert_eq!(Value::from(changed.event), json!({ "summary": "Neu" }));
        assert!(changed.dates.is_empty() && !changed.tell);
    }

    #[test]
    fn a_day_takes_the_time_away() {
        let day = with(plain(), json!({ "start": { "date": "2027-01-15" }, "end": { "date": "2027-01-16" } }));
        let when = event(std::slice::from_ref(&day)).details.when;
        let changed = sent(&[plain()], |event| event.details.when = when);
        assert_eq!(changed.event["start"], json!({ "date": "2027-01-15", "dateTime": null, "timeZone": null }));
        assert_eq!(changed.event["end"]["date"], "2027-01-16");
    }

    #[test]
    fn a_series_keeps_its_changed_and_cancelled_dates() {
        let moved = with(plain(), json!({ "id": "a_1", "recurringEventId": "a", "originalStartTime": at("2027-01-22T10:00:00+01:00"), "start": at("2027-01-22T12:00:00+01:00"), "end": at("2027-01-22T13:00:00+01:00") }));
        let gone = json!({ "id": "a_2", "recurringEventId": "a", "status": "cancelled", "originalStartTime": at("2027-01-29T10:00:00+01:00") });
        let items = [gone, moved, series()];
        let event = event(&items);
        assert_eq!(event.rule.as_deref(), Some("FREQ=WEEKLY"));
        assert_eq!(event.exceptions.len(), 2);
        assert_eq!(times(&event.exceptions[0].details.as_ref().unwrap().when), ["2027-01-22 12:00:00", "2027-01-22 13:00:00"]);
        assert!(event.exceptions[1].details.is_none());

        let changed = sent(&items, |event| event.exceptions[0].details.as_mut().unwrap().title = "Anders".into());
        assert!(changed.event.is_empty() && changed.left.is_empty());
        assert_eq!(changed.dates.len(), 1);
        // A changed date that is cancelled has to go there too.
        let cancelled = sent(&items, |event| event.exceptions[0].details = None);
        assert_eq!(cancelled.left, ["a_1"]);
        assert!(cancelled.event.contains_key("recurrence"));
        assert_eq!(changed.dates[0].0, "2027-01-22T09:00:00Z");
        assert_eq!(Value::from(changed.dates[0].1.clone()), json!({ "summary": "Anders" }));
    }

    #[test]
    fn a_date_is_cancelled_in_its_series() {
        let changed = sent(&[series()], |event| event.exceptions.push(domain::Exception { original: "2027-01-22T10:00".into(), details: None }));
        assert_eq!(Value::from(changed.event), json!({ "recurrence": ["RRULE:FREQ=WEEKLY", "EXDATE;TZID=Europe/Berlin:20270122T100000"] }));
        assert!(changed.dates.is_empty());
    }

    #[test]
    fn guests_are_told_and_keep_what_google_knows() {
        let mine = with(plain(), json!({ "attendees": [
            { "email": "kim@example.com", "self": true, "organizer": true, "responseStatus": "accepted" },
            { "email": "Alex@example.com", "displayName": "Alex", "responseStatus": "accepted", "comment": "gern" },
            { "email": "raum@resource.calendar.google.com", "resource": true, "responseStatus": "accepted" }
        ] }));
        let items = [mine];
        assert_eq!(event(&items).details.guests.len(), 1);
        let changed = sent(&items, |event| event.details.title = "Neu".into());
        assert!(changed.tell && !changed.event.contains_key("attendees"));
        assert!(!sent(&items, |event| event.details.reminders = vec![5]).tell);
        let changed = sent(&items, |event| event.details.guests.push(domain::Guest { email: "sam@example.com".into(), name: "".into(), optional: false, answer: Answer::Open }));
        let guests = changed.event["attendees"].as_array().unwrap();
        assert_eq!(guests.len(), 4);
        assert!(guests.iter().any(|guest| guest["comment"] == "gern") && guests.iter().any(|guest| guest["resource"] == true));
    }

    #[test]
    fn an_invitation_is_answered() {
        let items = [with(plain(), json!({ "organizer": { "email": "alex@example.com" }, "attendees": [
            { "email": "alex@example.com", "organizer": true, "responseStatus": "accepted" }, { "email": "kim@example.com", "self": true, "responseStatus": "needsAction" }
        ] }))];
        assert_eq!(event(&items).locked, Some(Lock::Invitation));
        let changed = sent(&items, |event| event.details.answer = Some(Answer::Accepted));
        assert_eq!(changed.event.keys().collect::<Vec<_>>(), ["attendees"]);
        assert!(changed.tell && changed.event["attendees"].as_array().unwrap().iter().all(|guest| guest["responseStatus"] == "accepted"));
    }

    #[test]
    fn the_user_is_known_by_every_address() {
        let items = [with(plain(), json!({ "organizer": { "email": "alex@example.com" }, "attendees": [
            { "email": "alex@example.com", "organizer": true, "responseStatus": "accepted" }, { "email": "k@example.org", "self": true, "responseStatus": "needsAction" }
        ] }))];
        assert_eq!(event(&items).locked, Some(Lock::Invitation));
        let changed = sent(&items, |event| event.details.answer = Some(Answer::Accepted));
        let guests = changed.event["attendees"].as_array().unwrap();
        assert_eq!(guests.len(), 2);
        assert!(guests.iter().any(|guest| guest["email"] == "k@example.org" && guest["responseStatus"] == "accepted"));
    }

    #[test]
    fn a_shared_calendar_does_not_invite_the_user() {
        let team = Extra { main: false, ..extra() };
        let guest = domain::Guest { email: "sam@example.com".into(), name: "".into(), optional: false, answer: Answer::Open };
        let mut new = event(&[plain()]);
        new.details.guests.push(guest);
        let raw = write(&new, None, Some(NAME), &owner(), DateTime::UNIX_EPOCH).unwrap();
        let made = changes(&[], NAME, &team, &raw).unwrap();
        assert_eq!(made.event["attendees"].as_array().unwrap().len(), 1);

        // Its owner invites, and the event can still be changed from here.
        let there = [with(plain(), json!({ "organizer": { "email": "boss@example.com", "self": true }, "attendees": made.event["attendees"] }))];
        let old = text(&there, NAME, &team).unwrap();
        let Reading::Event(mut event) = read(&old, Uuid::nil(), Uuid::nil(), &owner()) else { panic!("no event") };
        assert_eq!(event.locked, None);
        event.details.title = "Neu".into();
        let new = write(&event, Some(&old), None, &owner(), DateTime::UNIX_EPOCH).unwrap();
        assert_eq!(Value::from(changes(&there, NAME, &team, &new).unwrap().event), json!({ "summary": "Neu" }));
    }

    #[test]
    fn reminders_that_google_does_not_take_are_kept() {
        let changed = sent(&[plain()], |event| event.details.reminders = vec![-540, 5]);
        assert_eq!(changed.event["reminders"]["overrides"], json!([{ "method": "popup", "minutes": 5 }]));
        let there = with(plain(), json!({ "reminders": changed.event["reminders"], "extendedProperties": changed.event["extendedProperties"] }));
        let mut found = event(std::slice::from_ref(&there)).details.reminders;
        found.sort_unstable();
        assert_eq!(found, [-540, 5]);
        assert_eq!(sent(std::slice::from_ref(&there), |_| {}), Changes::default());
        let changed = sent(std::slice::from_ref(&there), |event| event.details.reminders = vec![5]);
        assert_eq!(Value::from(changed.event), json!({ "extendedProperties": { "private": { REMINDERS: null } } }));
        // Whoever changes them at Google is right.
        let other = with(there, json!({ "reminders": { "useDefault": false, "overrides": [{ "method": "email", "minutes": 30 }] } }));
        assert_eq!(event(std::slice::from_ref(&other)).details.reminders, [30]);
        let changed = sent(&[other], |event| event.details.reminders.push(15));
        assert_eq!(changed.event["reminders"]["overrides"], json!([{ "method": "popup", "minutes": 15 }, { "method": "email", "minutes": 30 }]));
    }

    #[test]
    fn a_meeting_link_stands_in_for_the_place() {
        let items = [with(plain(), json!({ "hangoutLink": "https://meet.google.com/abc-defg-hij" }))];
        assert_eq!(event(&items).details.location.expose(), "https://meet.google.com/abc-defg-hij");
        assert!(!sent(&items, |event| event.details.title = "Neu".into()).event.contains_key("location"));
        assert_eq!(sent(&items, |event| event.details.location = "Büro".into()).event["location"], "Büro");
    }

    #[test]
    fn a_call_is_asked_for_once_and_taken_away() {
        let call = |event: &mut Event| event.call = Some(Call::Meet);
        let asked = sent(&[plain()], call);
        assert_eq!(asked.event[CONFERENCE]["createRequest"], json!({ "requestId": "7f1c0f5e6f0b4a0e9a530d0c1b2a3f4e1", "conferenceSolutionKey": { "type": "hangoutsMeet" } }));
        assert_eq!(asked.event.len(), 1);
        // The request was heard, and the link comes later.
        let request = |status: &str| json!({ "conferenceData": { "createRequest": { "requestId": "x", "status": { "statusCode": status } } } });
        let waiting = [with(plain(), request("pending"))];
        assert_eq!(event(&waiting).call, Some(Call::Meet));
        assert!(!sent(&waiting, |event| event.details.title = "Neu".into()).event.contains_key(CONFERENCE));
        assert_eq!(event(&[with(plain(), request("failure"))]).call, None);

        let there = [with(plain(), json!({ "hangoutLink": "https://meet.google.com/abc-defg-hij" }))];
        assert_eq!(event(&there).call, None);
        assert_eq!(sent(&there, |event| event.details.location = "".into()).event[CONFERENCE], Value::Null);
        assert!(!sent(&there, |event| event.details.location = "Büro".into()).event.contains_key(CONFERENCE));
        // Behind a place there is a link already.
        let hidden = [with(plain(), json!({ "location": "Büro", "hangoutLink": "https://meet.google.com/abc-defg-hij" }))];
        let shown = sent(&hidden, |event| {
            event.details.location = "".into();
            event.call = Some(Call::Meet);
        });
        assert_eq!(shown.event, json!({ "location": "" }).as_object().unwrap().clone());
    }

    #[test]
    fn a_new_event_and_a_copy() {
        let mut new = event(&[plain()]);
        let raw = write(&new, None, Some(NAME), &owner(), DateTime::UNIX_EPOCH).unwrap();
        let made = changes(&[], NAME, &extra(), &raw).unwrap();
        assert_eq!(made.event["start"], json!({ "dateTime": "2027-01-15T10:00:00", "timeZone": "Europe/Berlin" }));
        assert!(!made.event.contains_key("attendees") && !made.event.contains_key("location") && !made.tell);

        new.locked = Some(Lock::Copy);
        let raw = write(&new, None, Some(NAME), &owner(), DateTime::UNIX_EPOCH).unwrap();
        let made = changes(&[], NAME, &extra(), &raw).unwrap();
        let there = with(plain(), json!({ "extendedProperties": made.event["extendedProperties"] }));
        assert_eq!(event(std::slice::from_ref(&there)).locked, Some(Lock::Copy));
        assert!(!made.event.contains_key("colorId"));

        new.details.color = Some("gray".into());
        let gray = write(&new, None, Some(NAME), &owner(), DateTime::UNIX_EPOCH).unwrap();
        assert_eq!(changes(&[], NAME, &extra(), &gray).unwrap().event["colorId"], "8");
        let sent = changes(std::slice::from_ref(&there), NAME, &extra(), &gray).unwrap();
        assert_eq!(Value::from(sent.event), json!({ "colorId": "8" }));
        let colored = with(there.clone(), json!({ "colorId": "8" }));
        assert_eq!(event(std::slice::from_ref(&colored)).details.color.as_deref(), Some("gray"));
        let back = changes(std::slice::from_ref(&colored), NAME, &extra(), &raw).unwrap();
        assert_eq!(Value::from(back.event), json!({ "colorId": null }));
        // Events that are no copies keep what they have there, and say nothing about it here.
        assert_eq!(event(&[with(plain(), json!({ "colorId": "8" }))]).details.color, None);
        // Someone who duplicates it gets an event of their own.
        let other = text(&[there], "other", &extra()).unwrap();
        assert!(matches!(read(&other, Uuid::nil(), Uuid::nil(), &owner()), Reading::Event(event) if event.locked.is_none()));
    }

    #[test]
    fn what_is_no_event_is_left_out() {
        let place = with(plain(), json!({ "eventType": "workingLocation" }));
        assert!(matches!(read(&text(&[place], NAME, &extra()).unwrap(), Uuid::nil(), Uuid::nil(), &owner()), Reading::Nothing));
        assert!(text(&[with(plain(), json!({ "start": {} }))], NAME, &extra()).is_none());
    }
}
