//! A store in memory that knows one booking, for tests of what is said about it. Whatever else is asked fails the test.
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::{DateTime, TimeDelta, Utc};
use domain::{Answer, Event, Lang, Offer, Text, Visitor};
use uuid::Uuid;

use crate::booking::{Booking, By, Status, Visit};
use crate::post::{Draft, Job, PostStore, Told};
use crate::{Access, Error, Versioned, billing, booking, ending, mirror, plan, sync, team, turns};

macro_rules! unasked {
    ($($name:ident($($arg:ty),*) -> $out:ty;)*) => {
        $(async fn $name(&self, $(_: $arg),*) -> Result<$out, Error> {
            panic!(concat!("nobody expected ", stringify!($name)))
        })*
    };
}

pub struct Kept {
    pub booking: Booking,
    pub location: Text,
    pub host_email: Option<Text>,
    pub told: Option<Told>,
    pub host_told: Option<Told>,
    pub sequence: i32,
    pub unsaid: String,
    pub last_mail: Option<String>,
    /// When the next mail is due, and how often it failed.
    pub job: Option<(DateTime<Utc>, i32)>,
}

#[derive(Clone)]
pub struct Mock(pub Arc<Mutex<Kept>>);

impl Mock {
    /// Someone booked an hour tomorrow, and nobody was told yet.
    pub fn booked(guest: &str, host: &str) -> Self {
        let start = Utc::now() + TimeDelta::days(1);
        let booking = Booking {
            id: Uuid::new_v4(),
            offer_id: None,
            title: "Gespräch".into(),
            visitor: Visitor { name: "Gast".into(), email: guest.into(), notes: Text::default(), tz: "Europe/Berlin".into(), lang: Lang::default() },
            status: Status::Accepted,
            reason: Text::default(),
            start,
            end: start + TimeDelta::hours(1),
            event_id: Some(Uuid::new_v4()),
            undelivered: false,
            answer: None,
            said: Text::default(),
            place: Text::default(),
            place_by_guest: false,
            call: None,
            answers: vec![],
            team_id: None,
            host_name: Text::default(),
            passed_to: Text::default(),
            lead_id: None,
        };
        let kept = Kept { booking, location: Text::default(), host_email: Some(host.into()), told: None, host_told: None, sequence: 0, unsaid: String::new(), last_mail: None, job: Some((Utc::now(), 0)) };
        Self(Arc::new(Mutex::new(kept)))
    }
}

impl PostStore for Mock {
    async fn letters_due(&self, lease: Duration, _: i64) -> Result<Vec<Job>, Error> {
        let mut kept = self.0.lock().unwrap();
        let Some((due, failures)) = kept.job.filter(|(due, _)| *due <= Utc::now()) else { return Ok(vec![]) };
        let until = due.max(Utc::now()) + lease;
        kept.job = Some((until, failures));
        Ok(vec![Job { visit: Visit::to(Uuid::nil(), Uuid::nil()), booking: kept.booking.id, until, failures }])
    }
    async fn draft(&self, _: Visit, booking: Uuid) -> Result<Option<Draft>, Error> {
        let kept = self.0.lock().unwrap();
        Ok((kept.booking.id == booking).then(|| Draft {
            booking: kept.booking.clone(),
            location: kept.location.clone(),
            key: Some("k".repeat(43)),
            told: kept.told.clone(),
            host_told: kept.host_told.clone(),
            sequence: kept.sequence,
            unsaid: kept.unsaid.as_str().into(),
            by: By::Guest,
            host: "Ada".into(),
            with: None,
            beside: vec![],
            in_calendar: true,
            goes_on: false,
            host_tz: "Europe/Berlin".into(),
            host_lang: Lang::try_from("de".to_owned()).unwrap(),
            host_email: kept.host_email.clone(),
        }))
    }
    async fn told_guest(&self, _: Visit, _: Uuid, told: &Told, sequence: i32, arrived: bool) -> Result<(), Error> {
        let mut kept = self.0.lock().unwrap();
        (kept.told, kept.sequence, kept.booking.undelivered, kept.booking.answer) = (Some(told.clone()), sequence, !arrived, None);
        Ok(())
    }
    async fn told_host(&self, _: Visit, _: Uuid, told: &Told) -> Result<(), Error> {
        self.0.lock().unwrap().host_told = Some(told.clone());
        Ok(())
    }
    async fn letter_done(&self, job: &Job) -> Result<(), Error> {
        self.0.lock().unwrap().job.take_if(|(due, _)| *due == job.until);
        Ok(())
    }
    async fn letter_later(&self, job: &Job, pause: Duration) -> Result<(), Error> {
        if let Some((due, failures)) = self.0.lock().unwrap().job.as_mut().filter(|(due, _)| *due == job.until) {
            (*due, *failures) = (Utc::now() + pause, *failures + 1);
        }
        Ok(())
    }
    async fn visit_about(&self, booking: Uuid) -> Result<Option<Visit>, Error> {
        Ok((self.0.lock().unwrap().booking.id == booking).then(|| Visit::to(Uuid::nil(), Uuid::nil())))
    }
    async fn undelivered(&self, _: Visit, _: Uuid) -> Result<(), Error> {
        self.0.lock().unwrap().booking.undelivered = true;
        Ok(())
    }
    async fn answered(&self, _: Visit, _: Uuid, answer: Answer) -> Result<(), Error> {
        self.0.lock().unwrap().booking.answer = Some(answer);
        Ok(())
    }
    async fn said(&self, _: Visit, _: Uuid, mail: Option<&str>, words: &str) -> Result<(), Error> {
        let mut kept = self.0.lock().unwrap();
        if mail.is_none() || kept.last_mail.as_deref() != mail {
            kept.unsaid = [kept.unsaid.as_str(), words].join("\n\n").trim_start().to_owned();
            (kept.booking.said, kept.last_mail, kept.job) = (words.into(), mail.map(Into::into), Some((Utc::now(), 0)));
        }
        Ok(())
    }
    async fn passed_on(&self, _: Visit, _: Uuid, words: &str) -> Result<(), Error> {
        let mut kept = self.0.lock().unwrap();
        if kept.unsaid == words {
            kept.unsaid.clear();
        }
        Ok(())
    }
    unasked! {
        unaligned(i64) -> Vec<Job>;
        aligned(&Job) -> ();
        remind(Visit, Uuid) -> ();
    }
}

impl crate::Store for Mock {
    unasked! {
        ready() -> ();
        open_session(&crate::Login, Option<Uuid>) -> crate::Session;
        speak(Uuid, &Lang, bool) -> bool;
        is_member(Uuid, Uuid) -> bool;
        term(Access) -> ending::Term;
        snapshot(Access) -> crate::Snapshot;
        apply(Access, crate::ChangeSet) -> crate::Snapshot;
        erase(Access, &crate::Subject, bool) -> ();
        pending_erasures() -> Vec<crate::Subject>;
        is_pending(&crate::Subject) -> bool;
        finish_erasure(&crate::Subject) -> ();
        keep_sign_in(&str, &crate::Login, &crate::Profile) -> ();
        kept_sign_in(&str) -> Option<(crate::Login, crate::Profile)>;
        end_sign_in(&str) -> ();
        forget_erasures() -> ();
    }
}

impl sync::SyncStore for Mock {
    unasked! {
        connect(Access, &str, &sync::Credential, &str) -> Uuid;
        disconnect(Access, Uuid) -> ();
        credential(Access, Uuid, &'static str) -> sync::Credential;
        renew(Access, Uuid, &Text, &Text) -> ();
        origin(Access, Uuid) -> (Option<String>, domain::Owner);
        link(Access, Uuid, &sync::Found) -> (Vec<sync::Link>, bool);
        choose(Access, Uuid, Uuid, bool) -> ();
        lost(Access) -> Vec<(Uuid, domain::Owner, sync::Known)>;
        etags(Access, Uuid) -> HashMap<String, Option<String>>;
        known(Access, Uuid, &[String]) -> Vec<sync::Known>;
        settle(Access, Uuid, Vec<sync::Settled>) -> bool;
        mark(Access, Uuid, Option<&str>) -> ();
        outgoing(Access, Uuid) -> Vec<sync::Outgoing>;
        reserve(Access, Uuid, Uuid, &str) -> bool;
        refuse(Access, Uuid, &str, Option<i64>) -> ();
        synced(Access, Uuid, &str, i64) -> ();
        refused(Access, Uuid, Uuid) -> (Uuid, sync::Known);
        found(Access, Uuid, Uuid) -> (Event, String);
        take(Access, Uuid, Duration) -> Option<sync::Job>;
        due(Duration, usize) -> Vec<sync::Job>;
        release(&sync::Job) -> ();
        start(&sync::Job, Duration) -> ();
        finish(&sync::Job, sync::Outcome) -> bool;
        hurry(Access, Duration) -> ();
        retry(Access, Uuid) -> ();
    }
}

impl mirror::MirrorStore for Mock {
    unasked! {
        mirror(Access, Uuid, &mirror::Sources) -> ();
        unmirror(Access, Uuid) -> ();
        reflections(Access) -> Vec<mirror::Reflection>;
        write_copies(Access, Vec<Event>, Vec<Versioned>) -> ();
        leaving(Access, Uuid) -> i64;
        insist(Access) -> ();
        postpone(Access) -> ();
        unreflected() -> Vec<(Uuid, Uuid)>;
    }
}

impl booking::BookingStore for Mock {
    async fn booking(&self, _: Visit, id: Uuid) -> Result<Option<Booking>, Error> {
        let kept = self.0.lock().unwrap();
        Ok((kept.booking.id == id).then(|| kept.booking.clone()))
    }
    async fn party(&self, _: Uuid) -> Result<Vec<booking::Fellow>, Error> {
        Ok(vec![])
    }
    unasked! {
        booking_setup(Access) -> booking::Setup;
        set_up(Access, booking::Command) -> ();
        visit(&str) -> Option<booking::Door>;
        visit_with(&str) -> Option<(Visit, Uuid)>;
        ledger(Visit, DateTime<Utc>, bool) -> booking::Ledger;
        enter(&[(Visit, booking::Entry<'_>)]) -> ();
    }
}

impl billing::BillingStore for Mock {
    unasked! {
        team_term(Uuid) -> ending::Term;
        account(billing::Payer) -> Option<billing::Account>;
        start_trial(billing::Payer, i32) -> ();
        keep_customer(billing::Payer, &str) -> ();
        expect_payment(billing::Payer) -> ();
        keep_subscription(billing::Payer, Option<&billing::Subscription>, Option<DateTime<Utc>>) -> ();
        compare_customer(&str) -> bool;
        billing_due(i64) -> Vec<billing::Due>;
        billing_done(&billing::Due, Option<Duration>) -> ();
        customers_to_forget(i64) -> Vec<(String, i32)>;
        forget_later(&str) -> ();
        customer_forgotten(&str, Option<Duration>) -> ();
    }
}

impl team::TeamStore for Mock {
    async fn invitation_returned(&self, _: Uuid) -> Result<bool, Error> {
        Ok(false)
    }
    unasked! {
        teams(Access) -> Vec<team::Team>;
        found_team(Access, &team::Founding) -> Uuid;
        role(Access, Uuid) -> Option<team::Role>;
        team(team::Seat) -> team::View;
        change_team(team::Seat, &team::Command, &str, bool) -> ();
        invitation(Access, &str) -> Text;
        join_team(Access, &str, &Text) -> Uuid;
        invitations_due(Duration, i64) -> Vec<team::Job>;
        invitation_draft(&team::Job) -> Option<team::Draft>;
        invitation_done(&team::Job, bool) -> ();
        invitation_later(&team::Job, Duration) -> ();
    }
}

impl turns::TurnStore for Mock {
    unasked! {
        team_setup(team::Seat, Uuid) -> turns::TeamSetup;
        set_team_up(team::Seat, Uuid, &turns::Command) -> ();
        shop(Uuid) -> turns::Shop;
        given(Uuid, Option<DateTime<Utc>>) -> Vec<turns::Given>;
        holder(Uuid, Uuid) -> Option<Visit>;
        pass(Visit, Visit, Option<&str>, booking::Entry<'_>, By) -> ();
        open_of(Uuid, Uuid) -> Vec<Uuid>;
        heir(Uuid, Uuid) -> Option<Visit>;
    }
}

impl plan::PlanStore for Mock {
    unasked! {
        choice(Access) -> plan::Choice;
        keep(Access, plan::Choice) -> ();
        offers(Access) -> Vec<Offer>;
        copies(Access) -> Vec<plan::Copy>;
    }
}

impl ending::EndingStore for Mock {
    unasked! {
        looks_due(i64) -> Vec<ending::Look>;
        state_of(ending::Owner) -> Option<ending::Found>;
        looked(&ending::Look, Option<&ending::Outcome>, &[Uuid]) -> ();
        look_later(&ending::Look, Duration) -> ();
        notes_due(Duration, i64) -> Vec<ending::Note>;
        reader(&ending::Note) -> Option<ending::Reader>;
        note_done(&ending::Note) -> ();
        note_later(&ending::Note, Duration) -> ();
        without_plans() -> Option<Vec<Uuid>>;
        give_trial(Uuid, i32) -> ();
        plans_started() -> ();
    }
}
