//! What happens around the end of a plan. Whether something pauses is always worked out when it is read, see `plan`. Here is only
//! what has to happen by itself: copies go from the calendars of others, and people hear of it in time.

use std::future::Future;
use std::time::Duration;

use chrono::{DateTime, TimeDelta, Utc};
use domain::{Lang, Plan, Set, Text};
use uuid::Uuid;

use crate::billing::TRIAL_DAYS;
use crate::post::{LEASE, Letter, MOST_FAILURES, Post, Unsent, write};
use crate::sync::Provider;
use crate::words::{fill, words};
use crate::{Access, Error, Identity, Service, Store};

/// How long before the end people hear of it.
const NOTICE: TimeDelta = TimeDelta::days(3);
/// Plans are only sold in Germany for now.
const ZONE: &str = "Europe/Berlin";

/// What someone may use, and for how long.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Term {
    pub plan: Plan,
    /// When only the free plan is left. Empty when it goes on by itself.
    pub until: Option<DateTime<Utc>>,
    /// It ends because nobody could be charged.
    pub failed: bool,
}
impl Term {
    pub const FREE: Self = Self { plan: Plan::Personal, until: None, failed: false };

    /// The best of all that count right now. Any of them that goes on means that nothing ends.
    pub fn best(all: impl IntoIterator<Item = Self>) -> Self {
        all.into_iter().filter(|term| term.plan != Plan::Personal).reduce(|a, b| {
            let last = match (a.until, b.until) {
                (None, _) => a,
                (_, None) => b,
                (one, other) => if one >= other { a } else { b },
            };
            Self { plan: a.plan.max(b.plan), ..last }
        }).unwrap_or(Self::FREE)
    }
    pub(crate) fn is_free(&self) -> bool {
        self.plan == Plan::Personal
    }
}

/// How it was at the last look.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Seen {
    pub paid: bool,
    pub failed: bool,
    /// The end that was announced already.
    pub told: Option<DateTime<Utc>>,
}

/// Whose plan it is about: a team, or a user with all they can use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Owner {
    pub id: Uuid,
    pub team: bool,
}

/// What is due for one of them.
pub struct Look {
    pub owner: Owner,
    pub jobs: Vec<i64>,
    pub failures: i32,
}

pub struct Found {
    /// Their own, or that of the team.
    pub workspace: Uuid,
    pub term: Term,
    pub seen: Seen,
    /// Who hears of it.
    pub readers: Vec<Uuid>,
    /// Whether the team offers anything.
    pub offers: bool,
}

/// What comes of a look.
#[derive(Debug, PartialEq, Eq)]
pub struct Outcome {
    pub seen: Seen,
    pub note: Option<Kind>,
    /// When to look again.
    pub again: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Soon(DateTime<Utc>),
    Over,
}

/// `pauses`: whether anything does without a plan. Otherwise there is nothing to tell.
fn outcome(seen: Seen, term: Term, pauses: bool, now: DateTime<Utc>) -> Outcome {
    let paid = !term.is_free();
    let mut next = Outcome { seen: Seen { paid, failed: term.failed, ..seen }, note: None, again: None };
    if let Some(until) = term.until {
        if now < until - NOTICE {
            next.again = Some(until - NOTICE);
        } else {
            // Something to pause can still be added.
            next.again = Some(until.min(now + TimeDelta::days(1)));
            if pauses && seen.told != Some(until) {
                next.seen.told = Some(until);
                next.note = Some(Kind::Soon(until));
            }
        }
    } else if paid {
        // The payment service may never say that it is over.
        next.again = Some(now + TimeDelta::days(1));
    }
    // The payment service has written about a failed payment already.
    if !paid && seen.paid && !seen.failed && pauses {
        next.note = Some(Kind::Over);
    }
    next
}

/// One mail to one person.
pub struct Note {
    pub id: i64,
    pub owner: Owner,
    pub reader: Uuid,
    pub kind: Kind,
    pub failures: i32,
}
pub struct Reader {
    pub email: Text,
    pub lang: Lang,
    /// Still in charge of the team, if it is about one.
    pub concerned: bool,
    /// Of the team.
    pub name: Text,
}

pub trait EndingStore: Send + Sync + 'static {
    fn looks_due(&self, most: i64) -> impl Future<Output = Result<Vec<Look>, Error>> + Send;
    /// Nothing when they are gone.
    fn state_of(&self, owner: Owner) -> impl Future<Output = Result<Option<Found>, Error>> + Send;
    /// Keeps what came of it and plans the mails, all at once. Nothing is left without an outcome.
    fn looked(&self, look: &Look, outcome: Option<&Outcome>, readers: &[Uuid]) -> impl Future<Output = Result<(), Error>> + Send;
    fn look_later(&self, look: &Look, pause: Duration) -> impl Future<Output = Result<(), Error>> + Send;
    fn notes_due(&self, lease: Duration, most: i64) -> impl Future<Output = Result<Vec<Note>, Error>> + Send;
    fn reader(&self, note: &Note) -> impl Future<Output = Result<Option<Reader>, Error>> + Send;
    fn note_done(&self, note: &Note) -> impl Future<Output = Result<(), Error>> + Send;
    fn note_later(&self, note: &Note, pause: Duration) -> impl Future<Output = Result<(), Error>> + Send;
    /// Everyone with an account, or nothing when this server has had plans before.
    fn without_plans(&self) -> impl Future<Output = Result<Option<Vec<Uuid>>, Error>> + Send;
    /// Lets the user and the teams they run try a plan, unless they have one or had their turn.
    fn give_trial(&self, user: Uuid, days: i32) -> impl Future<Output = Result<(), Error>> + Send;
    fn plans_started(&self) -> impl Future<Output = Result<(), Error>> + Send;
}

fn pause(failures: i32) -> Duration {
    Duration::from_secs(60 << failures.clamp(0, 8))
}

impl<I: Identity, S: Store, P: Provider> Service<I, S, P> {
    /// Call it before anyone can come in. Whoever had an account before there were plans gets the usual days to try them.
    pub async fn start_plans(&self) -> Result<(), Error> {
        if !self.plans {
            return Ok(());
        }
        if let Some(everyone) = self.store.without_plans().await? {
            for user in everyone {
                self.store.give_trial(user, TRIAL_DAYS).await?;
            }
            self.store.plans_started().await?;
        }
        Ok(())
    }

    /// Looks at every plan that changed or is about to end.
    pub async fn end_due(&self) -> Result<(), Error> {
        if !self.plans {
            // They wait for when there are plans again.
            return Ok(());
        }
        loop {
            let looks = self.store.looks_due(20).await?;
            if looks.is_empty() {
                return Ok(());
            }
            for look in looks {
                if let Err(error) = self.look_at(&look).await {
                    tracing::warn!(%error, "the end of a plan could not be handled");
                    self.store.look_later(&look, pause(look.failures)).await?;
                }
            }
        }
    }

    async fn look_at(&self, look: &Look) -> Result<(), Error> {
        let Some(found) = self.store.state_of(look.owner).await? else { return self.store.looked(look, None, &[]).await };
        if !look.owner.team {
            // Copies are with others, so they have to go and come back by themselves.
            self.renew(Access { user_id: look.owner.id, workspace_id: found.workspace }).await;
        }
        let pauses = self.pauses(look.owner, &found).await?;
        self.store.looked(look, Some(&outcome(found.seen, found.term, pauses, Utc::now())), &found.readers).await?;
        self.tell(found.workspace);
        self.posting.notify_one();
        Ok(())
    }

    async fn pauses(&self, owner: Owner, found: &Found) -> Result<bool, Error> {
        if owner.team {
            return Ok(found.offers);
        }
        let access = Access { user_id: owner.id, workspace_id: found.workspace };
        Ok(!self.paused_with(access, Plan::Personal.set()).await?.is_empty())
    }

    /// Mails about the end of plans.
    pub async fn note_due(&self, post: &impl Post, site: &str) -> Result<(), Error> {
        if !self.plans {
            return Ok(());
        }
        for note in self.store.notes_due(LEASE, 10).await? {
            let sent = match self.note(&note, site).await {
                Ok(Some(_)) if !self.letters.all.has_room(&()) => Err(Unsent::Later),
                Ok(Some(letter)) => post.send(letter).await.inspect(|()| _ = self.letters.all.take(())),
                Ok(None) => Ok(()),
                Err(_) => Err(Unsent::Later),
            };
            match sent {
                Err(Unsent::Later) if note.failures < MOST_FAILURES => self.store.note_later(&note, pause(note.failures)).await?,
                Err(_) => {
                    tracing::warn!("a mail about the end of a plan was given up");
                    self.store.note_done(&note).await?;
                }
                Ok(()) => self.store.note_done(&note).await?,
            }
        }
        Ok(())
    }

    /// Nothing when it is no longer true, for example because someone paid meanwhile.
    async fn note(&self, note: &Note, site: &str) -> Result<Option<Letter>, Error> {
        let Some(found) = self.store.state_of(note.owner).await? else { return Ok(None) };
        let holds = match note.kind {
            Kind::Soon(until) => found.term.until == Some(until),
            Kind::Over => found.term.is_free(),
        };
        if !holds || !self.pauses(note.owner, &found).await? {
            return Ok(None);
        }
        let Some(reader) = self.store.reader(note).await?.filter(|reader| reader.concerned) else { return Ok(None) };
        let w = words(&reader.lang);
        let day = match note.kind {
            Kind::Soon(until) => w.date(until, ZONE),
            Kind::Over => String::new(),
        };
        let values = [("day", day.as_str()), ("team", reader.name.expose())];
        let ([subject, lead], foot, path) = match (note.owner.team, note.kind) {
            (false, Kind::Soon(_)) => (&w.plan_soon, &w.plan_foot, "settings/plan".to_owned()),
            (false, Kind::Over) => (&w.plan_over, &w.plan_foot, "settings/plan".to_owned()),
            (true, Kind::Soon(_)) => (&w.team_soon, &w.team_foot, format!("bookings/team/{}/plan", note.owner.id)),
            (true, Kind::Over) => (&w.team_over, &w.team_foot, format!("bookings/team/{}/plan", note.owner.id)),
        };
        let mut facts = vec![];
        if !note.owner.team {
            let paused = self.paused_with(Access { user_id: note.owner.id, workspace_id: found.workspace }, Plan::Personal.set()).await?;
            // How many and not which: the names are nobody's business in a mail.
            for (name, count) in [(&w.paused_offers, paused.offers.len()), (&w.paused_copies, paused.copies.len())] {
                facts.extend((count > 0).then(|| (name.as_str(), count.to_string())));
            }
        }
        let button = (w.see_plan.as_str(), format!("{site}/{path}"));
        let (text, html) = write(&reader.lang, &fill(lead, &values), &facts, None, Some(&button), &fill(foot, &values));
        Ok(Some(Letter { to: reader.email.expose().to_owned(), from: "Trinday".into(), reply_to: None, id: format!("plan-{}", note.id), subject: fill(subject, &values), text, html, invite: None }))
    }

    /// Whether guests can book with the team. What was booked stays, whatever this says.
    pub(crate) async fn is_team_open(&self, team: Uuid) -> Result<bool, Error> {
        Ok(!self.plans || self.store.team_term(team).await?.plan.set().teams)
    }

    pub(crate) async fn set_of(&self, access: Access) -> Result<Set, Error> {
        if self.plans { Ok(self.store.term(access).await?.plan.set()) } else { Ok(Set::FULL) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(day: i64) -> DateTime<Utc> {
        DateTime::UNIX_EPOCH + TimeDelta::days(day)
    }
    fn until(end: i64) -> Term {
        Term { plan: Plan::Pro, until: Some(day(end)), failed: false }
    }
    const ON: Term = Term { plan: Plan::Pro, until: None, failed: false };

    /// Looks whenever it asks for it, and gives what was told when.
    fn follow(term: impl Fn(DateTime<Utc>) -> Term, pauses: bool) -> Vec<(i64, Kind)> {
        let (mut now, mut seen, mut told) = (day(0), Seen::default(), vec![]);
        for _ in 0..20 {
            let next = outcome(seen, term(now), pauses, now);
            told.extend(next.note.map(|kind| ((now - day(0)).num_days(), kind)));
            // A second look at the same time, as after any change, tells nothing anew.
            assert_eq!(outcome(next.seen, term(now), pauses, now).note, None);
            seen = next.seen;
            let Some(again) = next.again else { break };
            assert!(again > now, "it would never stop");
            now = again;
        }
        told
    }

    #[test]
    fn everyone_hears_of_the_end_twice() {
        let ends = |now| if now < day(14) { until(14) } else { Term::FREE };
        assert_eq!(follow(ends, true), [(11, Kind::Soon(day(14))), (14, Kind::Over)]);
        assert_eq!(follow(ends, false), [], "nothing pauses, so there is nothing to tell");
        assert_eq!(follow(|_| ON, true), []);
        assert_eq!(follow(|_| Term::FREE, true), [], "never had a plan");
    }

    #[test]
    fn after_a_failed_payment_only_the_notice_is_ours() {
        let ends = |now| if now < day(14) { Term { failed: true, ..until(14) } } else { Term::FREE };
        assert_eq!(follow(ends, true), [(11, Kind::Soon(day(14)))]);
    }

    #[test]
    fn paying_in_time_ends_the_story() {
        let paid = |now| if now < day(12) { until(14) } else { ON };
        assert_eq!(follow(paid, true), [(11, Kind::Soon(day(14)))]);
        // Cancelled later: another end, so another notice.
        let seen = Seen { paid: true, failed: false, told: Some(day(14)) };
        assert_eq!(outcome(seen, until(44), true, day(42)).note, Some(Kind::Soon(day(44))));
    }

    #[test]
    fn whoever_loses_a_team_hears_of_it_at_once() {
        let seen = Seen { paid: true, ..Seen::default() };
        assert_eq!(outcome(seen, Term::FREE, true, day(3)).note, Some(Kind::Over));
        assert_eq!(outcome(seen, ON, true, day(3)).note, None, "a plan of their own goes on");
    }

    #[test]
    fn the_longest_of_several_plans_counts() {
        let team = Term { plan: Plan::Team, until: Some(day(5)), failed: true };
        assert_eq!(Term::best([]), Term::FREE);
        assert_eq!(Term::best([Term::FREE, until(9)]), until(9));
        assert_eq!(Term::best([team, until(9)]), Term { plan: Plan::Team, ..until(9) });
        assert_eq!(Term::best([ON, team]), Term { plan: Plan::Team, ..ON });
        assert_eq!(Term::best([until(5), Term { until: Some(day(9)), ..team }]).failed, true);
    }
}
