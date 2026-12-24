use chrono::{DateTime, Utc};
use domain::{Answer, Invitation, read_reply};

fn utc(text: &str) -> DateTime<Utc> {
    format!("{text}:00Z").parse().unwrap()
}
fn invitation(cancelled: bool) -> String {
    let guest = "sehr.lange.adresse.eines.gastes.der.viel.schreibt@mail.example.com";
    Invitation {
        uid: "abc", sequence: 3, cancelled, title: "Gespräch; kurz", location: "", notes: "Zeile\nzwei", host: ("Ada \"B\"\r\nX:1", "termine@example.org"), guest,
        start: utc("2027-01-06T09:00"), end: utc("2027-01-06T10:00"),
    }
    .write(utc("2026-12-24T12:00"))
}

#[test]
fn an_invitation_has_what_programs_need() {
    let text = invitation(false);
    let flat = text.replace("\r\n ", "");
    for line in [
        "METHOD:REQUEST", "UID:abc", "SEQUENCE:3", "DTSTAMP:20261224T120000Z", "DTSTART:20270106T090000Z", "DTEND:20270106T100000Z", "SUMMARY:Gespräch\\; kurz",
        "DESCRIPTION:Zeile\\nzwei", "ORGANIZER;CN=\"Ada BX:1\":mailto:termine@example.org", "STATUS:CONFIRMED",
        "ATTENDEE;ROLE=REQ-PARTICIPANT;PARTSTAT=NEEDS-ACTION;RSVP=TRUE:mailto:sehr.lange.adresse.eines.gastes.der.viel.schreibt@mail.example.com",
    ] {
        assert!(flat.split("\r\n").any(|found| found == line), "{line} is missing in\n{flat}");
    }
    assert!(!flat.contains("LOCATION") && text.split("\r\n").all(|line| line.len() <= 75));
    let gone = invitation(true);
    assert!(gone.contains("METHOD:CANCEL") && gone.contains("STATUS:CANCELLED"));
}

#[test]
fn reads_what_programs_answer() {
    // As Outlook writes it, with folded lines.
    let text = "BEGIN:VCALENDAR\r\nMETHOD:REPLY\r\nPRODID:Microsoft Exchange Server 2010\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nATTENDEE;PARTSTAT=DECLINED;CN=Gast:MAILTO:Gast@Exam\r\n ple.com\r\nCOMMENT;LANGUAGE=de-DE:Leider krank\\, sorry\\n\r\nUID:abc\r\nSEQUENCE:0\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    let reply = read_reply(text).unwrap();
    assert_eq!((reply.uid.as_str(), reply.email.expose(), reply.answer, reply.comment.expose()), ("abc", "gast@example.com", Answer::Declined, "Leider krank, sorry"));
    assert_eq!(read_reply(&text.replace("DECLINED", "ACCEPTED")).unwrap().answer, Answer::Accepted);
    assert_eq!((reply.sequence, read_reply(&text.replace("SEQUENCE:0", "SEQUENCE:4")).unwrap().sequence), (None, Some(4)));
    for wrong in [text.replace("REPLY", "REQUEST"), text.replace("UID:abc\r\n", ""), text.replace("UID:abc", "ATTENDEE:mailto:b@example.com\r\nUID:abc"), "kaputt".into()] {
        assert_eq!(read_reply(&wrong), None);
    }
    assert_eq!(read_reply(&invitation(false)), None, "our own invitation is no answer");
}
