//! Invitations by mail (RFC 5546), and what programs send back when someone presses yes or no.

use chrono::{DateTime, Utc};

use crate::event::Text;
use crate::guests::{Answer, plain_name, valid_email};
use crate::ical::{Lines, stamp};
use crate::resource::parse;

pub struct Invitation<'a> {
    /// Comes back with every answer.
    pub uid: &'a str,
    /// Has to rise with every message about it.
    pub sequence: i32,
    /// Takes it out of the calendar again.
    pub cancelled: bool,
    pub title: &'a str,
    pub location: &'a str,
    /// A link to change it, for example.
    pub notes: &'a str,
    /// Who invites. Answers go to this address.
    pub host: (&'a str, &'a str),
    pub guest: &'a str,
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
}

impl Invitation<'_> {
    pub fn method(&self) -> &'static str {
        if self.cancelled { "CANCEL" } else { "REQUEST" }
    }

    pub fn write(&self, now: DateTime<Utc>) -> String {
        let mut out = Lines::default();
        let (name, address) = self.host;
        for (name, value) in [("BEGIN", "VCALENDAR"), ("VERSION", "2.0"), ("PRODID", "-//Trinday//Booking//EN"), ("CALSCALE", "GREGORIAN"), ("METHOD", self.method()), ("BEGIN", "VEVENT"), ("UID", self.uid)] {
            out.add(name, value);
        }
        out.add("SEQUENCE", &self.sequence.to_string());
        for (name, time) in [("DTSTAMP", now), ("DTSTART", self.start), ("DTEND", self.end)] {
            out.add(name, &stamp(time));
        }
        out.text("SUMMARY", self.title);
        for (name, text) in [("LOCATION", self.location), ("DESCRIPTION", self.notes)] {
            if !text.is_empty() {
                out.text(name, text);
            }
        }
        out.add(&format!("ORGANIZER;CN=\"{}\"", plain_name(name)), &format!("mailto:{address}"));
        // Without an open answer many programs show no buttons.
        out.add("ATTENDEE;ROLE=REQ-PARTICIPANT;PARTSTAT=NEEDS-ACTION;RSVP=TRUE", &format!("mailto:{}", self.guest));
        out.add("STATUS", if self.cancelled { "CANCELLED" } else { "CONFIRMED" });
        out.add("TRANSP", "OPAQUE");
        out.add("END", "VEVENT");
        out.add("END", "VCALENDAR");
        out.0
    }
}

/// What a calendar program answered.
#[derive(Debug, PartialEq, Eq)]
pub struct Reply {
    pub uid: String,
    /// In lower case.
    pub email: Text,
    pub answer: Answer,
    pub comment: Text,
    /// Of the invitation they answered. Some programs leave it out or always write 0.
    pub sequence: Option<i32>,
}

/// `None` for anything that is no answer of exactly one person.
pub fn read_reply(text: &str) -> Option<Reply> {
    let calendar = parse(text)?;
    if !calendar.is("METHOD", "REPLY") {
        return None;
    }
    let event = calendar.parts("VEVENT").next()?;
    let mut guests = event.all("ATTENDEE");
    let (guest, None) = (guests.next()?, guests.next()) else { return None };
    let comment = event.get("COMMENT").map(|comment| comment.text()).unwrap_or_default();
    Some(Reply {
        uid: event.value("UID")?.trim().to_owned(),
        email: guest.mail().filter(|email| valid_email(email))?.as_str().into(),
        answer: guest.answer(),
        sequence: event.value("SEQUENCE").and_then(|sequence| sequence.trim().parse().ok()).filter(|sequence| *sequence > 0),
        comment: comment.chars().take(1000).collect::<String>().trim().into(),
    })
}
