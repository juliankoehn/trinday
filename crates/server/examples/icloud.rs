//! A stand-in for iCloud to try the app without an account: `CALENDAR_ICLOUD_URL=http://127.0.0.1:4899`.
//! The account is `ich@example.com`, the password `abcd-efgh`.

#[path = "../tests/common/fake.rs"]
#[allow(dead_code)]
mod fake;

#[tokio::main]
async fn main() {
    let fake = fake::Fake::start(4899).await;
    println!("{}", fake.url);
    // Enough to notice when something is slow.
    let many = std::env::args().nth(1).and_then(|n| n.parse().ok()).unwrap_or(0);
    for n in 0..many {
        let day = format!("20{}{:02}{:02}", 20 + n % 7, 1 + n % 12, 1 + n % 28);
        let raw = fake::event(&format!("many-{n}"), &format!("Termin {n}"), "").replace("20261223", &day);
        fake.data().put(&format!("/1/calendars/home/many-{n}.ics"), &raw);
    }
    let guests = "ORGANIZER;CN=Kim Sommer:mailto:kim@example.com\nATTENDEE;PARTSTAT=NEEDS-ACTION;RSVP=TRUE:mailto:ich@example.com\nATTENDEE:mailto:kim@example.com\nATTENDEE;CN=Lou Berger;PARTSTAT=ACCEPTED:mailto:lou@example.com\nATTENDEE;CN=Sam;ROLE=OPT-PARTICIPANT;PARTSTAT=DECLINED:mailto:sam@example.com\n";
    fake.data().put("/1/calendars/family/dinner.ics", &fake::event("dinner", "Essen mit Oma", "LOCATION:Bei Oma\n").replace("T090000", "T180000").replace("T100000", "T203000"));
    fake.data().put("/1/calendars/home/round.ics", &fake::event("round", "Hausversammlung", guests).replace("20261223", "20261224"));
    fake.data().put("/1/calendars/home/weekly.ics", &fake::event("weekly", "Teamrunde", &format!("{guests}RRULE:FREQ=WEEKLY\n")).replace("T090000", "T140000").replace("T100000", "T150000"));
    fake.data().put("/1/calendars/school/party.ics", &fake::event("party", "Weihnachtsferien", "").replace("20261223T090000", "20261221T080000"));
    std::future::pending::<()>().await;
}
