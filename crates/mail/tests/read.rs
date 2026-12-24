use mail::{Received, read};

const DECLINED: &str = "From: Gast <Gast@Example.com>
To: termine@example.org
Subject: Abgelehnt: Gespräch
In-Reply-To: <0b1c.2@example.org>
References: <0b1c.1@example.org>
 <0b1c.2@example.org>
MIME-Version: 1.0
Content-Type: multipart/alternative; boundary=\"b\"

--b
Content-Type: text/plain; charset=utf-8

Leider krank
--b
Content-Type: text/calendar; charset=\"utf-8\"; method=REPLY
Content-Transfer-Encoding: base64

QkVHSU46VkNBTEVOREFSDQpNRVRIT0Q6UkVQTFkNCkVORDpWQ0FMRU5EQVINCg==
--b--
";

#[test]
fn reads_an_answer_from_a_calendar() {
    let mail = read(DECLINED.replace('\n', "\r\n").as_bytes());
    assert_eq!(mail.from, "gast@example.com");
    assert_eq!(mail.answers, ["0b1c.2", "0b1c.1"]);
    assert_eq!(mail.calendar.as_deref(), Some("BEGIN:VCALENDAR\r\nMETHOD:REPLY\r\nEND:VCALENDAR\r\n"));
    assert_eq!(mail.text.trim(), "Leider krank");
    assert!(!mail.automatic && !mail.bounce);
}

#[test]
fn tells_programs_from_people() {
    let away = read(b"From: a@example.com\r\nAuto-Submitted: auto-replied\r\nIn-Reply-To: <x.1@example.org>\r\n\r\nIch bin im Urlaub\r\n");
    assert!(away.automatic && !away.bounce);
    assert!(!read(b"From: a@example.com\r\nAuto-Submitted: no\r\n\r\nHallo\r\n").automatic);
    let report = |action: &str| {
        format!("From: MAILER-DAEMON@example.net\r\nContent-Type: multipart/report; report-type=delivery-status; boundary=b\r\n\r\n--b\r\nContent-Type: text/plain\r\n\r\nSorry\r\n--b\r\nContent-Type: message/delivery-status\r\n\r\nReporting-MTA: dns; x\r\n\r\nFinal-Recipient: rfc822; a@example.com\r\nAction: {action}\r\nStatus: 5.1.1\r\n\r\n--b\r\nContent-Type: text/rfc822-headers\r\n\r\nMessage-ID: <0b1c.7@example.org>\r\nSubject: x\r\n\r\n--b--\r\n")
    };
    let failed = read(report("failed").as_bytes());
    assert_eq!((failed.bounce, failed.automatic, failed.answers), (true, true, vec!["0b1c.7".to_owned()]));
    assert!(!read(report("delayed").as_bytes()).bounce);
}

#[test]
fn rubbish_is_no_answer() {
    for raw in [&b""[..], b"\0\xff\xfe", b"Content-Type: multipart/mixed; boundary=b\r\n\r\n--b"] {
        let mail = read(raw);
        assert_eq!((mail.from, mail.answers, mail.calendar), (Received::default().from, vec![], None));
    }
}
