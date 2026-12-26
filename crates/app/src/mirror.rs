//! Copies of events in other calendars, so others see that the time is taken. They say "Belegt" in the
//! language of the user, or the calendar and the title where the user wants it, and are always private.
//!
//! A copy says nothing but when and what. So nobody has to remember what it stands for: the times that should be there are
//! compared with those that are.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::future::Future;

use chrono::{DateTime, TimeDelta, Utc};
use domain::{Details, Event, Lang, Lock, Text, When, busy_with_title, valid_color};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{Access, Error, Identity, Service, Store, Versioned, sync::Provider, words::{says_busy, words}};

/// Until an app says what the user reads it in. All copies were German once, so none is renamed without need.
const FIRST_LANG: &str = "de";
/// How far ahead the dates of a series are copied.
const AHEAD: TimeDelta = TimeDelta::days(183);
/// What a title may have.
const LONGEST: usize = 1000;
const MOST_SOURCES: usize = 50;

/// The events of `sources` show up in `target`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Mirror {
    pub target: Uuid,
    pub sources: Vec<Uuid>,
    /// Those of them whose titles come along.
    pub titled: Vec<Uuid>,
    /// The colours of the copies, for those that have one.
    pub colors: BTreeMap<Uuid, String>,
    /// How many copies the provider did not accept.
    pub refused: i64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sources {
    pub sources: Vec<Uuid>,
    #[serde(default)]
    pub titled: Vec<Uuid>,
    #[serde(default)]
    pub colors: BTreeMap<Uuid, String>,
}

/// How the events of one calendar look in another.
#[derive(Debug, Clone, Default)]
pub struct Look {
    /// The name of the calendar, when the titles come along.
    pub name: Option<String>,
    pub color: Option<String>,
}

/// What there is to compare for one target.
pub struct Reflection {
    pub target: Uuid,
    /// Nothing is copied there any more.
    pub ended: bool,
    /// What the user reads the app in, if it is known.
    pub lang: Option<Lang>,
    /// By the calendar they come from.
    pub looks: HashMap<Uuid, Look>,
    /// Calendars that are not copied without a plan.
    pub paused: HashSet<Uuid>,
    pub events: Vec<Event>,
    pub copies: Vec<Event>,
}

impl Reflection {
    /// Copies of the others go, except those that are over: they are history, and would not come back with the next plan.
    fn pause(&mut self, goes_on: impl Fn(Uuid, Uuid) -> bool) {
        self.paused = self.events.iter().map(|event| event.calendar_id).filter(|source| !goes_on(*source, self.target)).collect();
    }
}

pub trait MirrorStore: Send + Sync + 'static {
    /// Without sources nothing is copied to the target any more.
    fn mirror(&self, access: Access, target: Uuid, sources: &Sources) -> impl Future<Output = Result<(), Error>> + Send;
    /// Copies nothing more to any calendar of the account.
    fn unmirror(&self, access: Access, connection: Uuid) -> impl Future<Output = Result<(), Error>> + Send;
    fn reflections(&self, access: Access) -> impl Future<Output = Result<Vec<Reflection>, Error>> + Send;
    /// Completely or not at all.
    fn write_copies(&self, access: Access, upsert: Vec<Event>, delete: Vec<Versioned>) -> impl Future<Output = Result<(), Error>> + Send;
    /// How many copies are still at the provider, or on their way there.
    fn leaving(&self, access: Access, connection: Uuid) -> impl Future<Output = Result<i64, Error>> + Send;
    /// Copies the provider refused to delete are tried again.
    fn insist(&self, access: Access) -> impl Future<Output = Result<(), Error>> + Send;
    /// Lets `unreflected` return the workspace again.
    fn postpone(&self, access: Access) -> impl Future<Output = Result<(), Error>> + Send;
    /// Users and workspaces with copies that nobody looked at today. Each is returned once a day.
    fn unreflected(&self) -> impl Future<Output = Result<Vec<(Uuid, Uuid)>, Error>> + Send;
}

impl<I: Identity, S: Store, P: Provider> Service<I, S, P> {
    pub async fn mirror(&self, token: &str, workspace_id: Uuid, target: Uuid, wished: &Sources) -> Result<(), Error> {
        let Sources { sources, titled, colors } = wished;
        let access = self.authorize(token, workspace_id).await?;
        if sources.len() > MOST_SOURCES || sources.contains(&target) || sources.iter().collect::<HashSet<_>>().len() != sources.len() || titled.iter().chain(colors.keys()).any(|id| !sources.contains(id)) || !colors.values().all(|color| valid_color(color)) {
            return Err(Error::Invalid);
        }
        {
            let _turn = self.counter.turn(workspace_id).lock().await;
            self.may_copy(access, target, sources).await?;
            self.store.mirror(access, target, wished).await?;
        }
        self.reflect(access).await?;
        self.tell(workspace_id);
        Ok(())
    }

    /// Brings all copies of a workspace up to date.
    pub(crate) async fn reflect(&self, access: Access) -> Result<(), Error> {
        // One after the other, so the last one sees everything that was saved before.
        let _turn = self.copying.lock().await;
        for _ in 0..5 {
            let (mut upsert, mut delete) = (vec![], vec![]);
            let going = self.going(access).await?;
            for mut reflection in self.store.reflections(access).await? {
                if let Some(going) = &going {
                    reflection.pause(|source, target| going.contains(&(source, target)));
                }
                compare(reflection, Utc::now(), &mut upsert, &mut delete);
            }
            if upsert.is_empty() && delete.is_empty() {
                return Ok(());
            }
            match self.store.write_copies(access, upsert, delete).await {
                // A sync touched one of them at this moment.
                Err(Error::Stale) => {}
                done => {
                    self.wake.notify_one();
                    return done;
                }
            }
        }
        Err(Error::Stale)
    }

    /// For changes that are saved, whatever becomes of their copies. What fails is done soon after.
    pub(crate) async fn renew(&self, access: Access) {
        if let Err(error) = self.reflect(access).await {
            tracing::warn!(%error, "copies could not be renewed");
            if let Err(error) = self.store.postpone(access).await {
                tracing::warn!(%error, "copies are only renewed tomorrow");
            }
        }
    }

    /// Series go on, so their copies have to follow every day.
    pub async fn reflect_due(&self) -> Result<(), Error> {
        for (user_id, workspace_id) in self.store.unreflected().await? {
            if self.store.is_member(user_id, workspace_id).await? {
                let access = Access { user_id, workspace_id };
                // One workspace that does not work must not stop the others.
                if let Err(error) = self.store.insist(access).await {
                    tracing::warn!(%error, "refused copies are not tried again today");
                }
                self.renew(access).await;
            }
        }
        Ok(())
    }
}

fn compare(Reflection { target, ended, lang, looks, paused, events, copies }: Reflection, now: DateTime<Utc>, upsert: &mut Vec<Event>, delete: &mut Vec<Versioned>) {
    // Whole days, or a copy would be missing or too much depending on the time of day.
    let until = (now + AHEAD).date_naive().and_time(chrono::NaiveTime::MIN).and_utc();
    let lang = lang.or_else(|| Lang::try_from(FIRST_LANG.to_owned()).ok()).unwrap_or_default();
    let busy = words(&lang).busy.as_str();
    let look = |event: &Event| looks.get(&event.calendar_id).cloned().unwrap_or_default();
    // The titles and their colours.
    let mut wanted: HashMap<When, HashMap<Text, Option<String>>> = HashMap::new();
    let mut untitled: HashMap<When, Option<String>> = HashMap::new();
    // An event nobody can read is not shown either.
    for event in events.iter().filter(|event| !ended && !paused.contains(&event.calendar_id)) {
        let Look { name, color } = look(event);
        for (when, title) in busy_with_title(event, now, until).unwrap_or_default() {
            let titles = wanted.entry(when.clone()).or_default();
            match name.as_ref().filter(|_| !title.expose().trim().is_empty()) {
                Some(name) => {
                    titles.insert(named(name, &title), color.clone());
                }
                None => {
                    // One copy can stand for several events, so it takes the first colour there is.
                    let known = untitled.entry(when).or_default();
                    *known = known.take().or_else(|| color.clone());
                }
            }
        }
    }
    for (when, titles) in wanted.iter_mut().filter(|(_, titles)| titles.is_empty()) {
        titles.insert(busy.into(), untitled.remove(when).flatten());
    }
    let known: HashSet<&str> = events.iter().filter(|event| look(event).name.is_some()).flat_map(|event| event.exceptions.iter().filter_map(|one| one.details.as_ref()).chain([&event.details])).map(|details| details.title.expose()).collect();
    let mut spare = vec![];
    for copy in copies {
        if !ended && copy.details.when.ended(now) {
            // What is over stays as it was, but shows no title that is not to be seen any more.
            let title = copy.details.title.expose();
            // The calendar may have had another name then, or none in front.
            let bare = title.match_indices("] ").map(|(at, found)| &title[at + found.len()..]);
            if !says_busy(title) && !known.contains(title) && !(title.starts_with('[') && bare.into_iter().any(|bare| known.contains(bare))) {
                upsert.push(Event { details: Details { title: busy.into(), ..copy.details }, ..copy });
            }
            continue;
        }
        match wanted.get_mut(&copy.details.when).and_then(|titles| titles.remove(&copy.details.title)) {
            Some(color) if color == copy.details.color => {}
            Some(color) => upsert.push(Event { details: Details { color, ..copy.details }, ..copy }),
            None => spare.push(copy),
        }
    }
    let mut missing: Vec<_> = wanted.into_iter().flat_map(|(when, titles)| titles.into_iter().map(move |(title, color)| (when.clone(), title, color))).collect();
    missing.sort_by_cached_key(|(when, title, _)| (when.sort_key(), title.expose().to_owned()));
    // One that only gets another title keeps its time.
    for (when, title, color) in std::mem::take(&mut missing) {
        match spare.iter().position(|copy| copy.details.when == when) {
            Some(at) => {
                let copy = spare.swap_remove(at);
                upsert.push(Event { details: Details { title, color, ..copy.details }, ..copy });
            }
            None => missing.push((when, title, color)),
        }
    }
    let mut spare = spare.into_iter();
    for (when, title, color) in missing {
        // Moving one is less to send than removing it and adding another.
        upsert.push(match spare.next() {
            Some(copy) => Event { details: Details { when, title, color, ..copy.details }, ..copy },
            None => copy_at(target, when, title, color),
        });
    }
    delete.extend(spare.map(|copy| Versioned { id: copy.id, version: copy.version }));
}

/// So the user sees where it comes from.
fn named(calendar: &str, title: &Text) -> Text {
    let all = format!("[{}] {}", calendar.trim(), title.expose());
    all.chars().take(LONGEST).collect::<String>().as_str().into()
}

fn copy_at(target: Uuid, when: When, title: Text, color: Option<String>) -> Event {
    let details = Details {
        title,
        location: "".into(),
        notes: "".into(),
        reminders: vec![],
        color,
        free: false,
        private: true,
        guests: vec![],
        answer: None,
        when,
    };
    Event { id: Uuid::new_v4(), calendar_id: target, details, rule: None, exceptions: vec![], task: None, locked: Some(Lock::Copy), organizer: None, call: None, version: 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TITLE: &str = "Belegt";
    const HOME: Uuid = Uuid::from_u128(1);
    const FAMILY: Uuid = Uuid::from_u128(2);
    const WORK: Uuid = Uuid::from_u128(9);

    fn at(day: u32, title: &str) -> Event {
        let when = When::timed(&format!("2027-01-{day}T10:00"), &format!("2027-01-{day}T11:00"), "Europe/Berlin").unwrap();
        copy_at(WORK, when, title.into(), None)
    }
    fn event(calendar_id: Uuid, day: u32, title: &str) -> Event {
        Event { calendar_id, locked: None, ..at(day, title) }
    }
    /// The titles that are written, and how many copies go.
    fn compared(titled: &[Uuid], events: Vec<Event>, copies: Vec<Event>) -> (Vec<String>, usize) {
        let (mut upsert, mut delete) = (vec![], vec![]);
        let reflection = Reflection { target: WORK, ended: false, lang: None, paused: HashSet::new(), looks: titled.iter().map(|id| (*id, Look { name: Some("Familie".into()), color: None })).collect(), events, copies };
        compare(reflection, "2027-01-15T00:00:00Z".parse().unwrap(), &mut upsert, &mut delete);
        (upsert.iter().map(|copy| copy.details.title.expose().to_owned()).collect(), delete.len())
    }

    #[test]
    fn a_title_says_more_than_belegt_at_the_same_time() {
        let events = || vec![event(HOME, 20, "Therapie"), event(FAMILY, 20, "Elternabend"), event(FAMILY, 21, " ")];
        assert_eq!(compared(&[FAMILY], events(), vec![]), (vec!["[Familie] Elternabend".into(), TITLE.into()], 0));
        assert_eq!(compared(&[], events(), vec![]), (vec![TITLE.into(), TITLE.into()], 0));
        assert_eq!(compared(&[FAMILY], events(), vec![at(20, "[Familie] Elternabend"), at(21, TITLE)]), (vec![], 0));
        // One from before the calendar was named only gets its title.
        assert_eq!(compared(&[FAMILY], events(), vec![at(20, "Elternabend"), at(21, TITLE)]), (vec!["[Familie] Elternabend".into()], 0));
        let long = "ä".repeat(1000);
        assert_eq!(compared(&[FAMILY], vec![event(FAMILY, 20, &long)], vec![]).0[0].chars().count(), 1000);
    }

    #[test]
    fn what_is_over_loses_a_title_nobody_should_see_any_more() {
        let events = || vec![event(FAMILY, 12, "Elternabend")];
        assert_eq!(compared(&[FAMILY], events(), vec![at(12, "Elternabend")]), (vec![], 0));
        assert_eq!(compared(&[FAMILY], events(), vec![at(12, "[Alter [Name]] Elternabend")]), (vec![], 0));
        assert_eq!(compared(&[], events(), vec![at(12, "[Familie] Elternabend")]), (vec![TITLE.into()], 0));
        assert_eq!(compared(&[], events(), vec![at(12, "Elternabend")]), (vec![TITLE.into()], 0));
        assert_eq!(compared(&[], events(), vec![at(12, TITLE)]), (vec![], 0));
    }

    #[test]
    fn what_pauses_goes_except_what_is_over() {
        let (mut upsert, mut delete) = (vec![], vec![]);
        let looks = HashMap::from([(FAMILY, Look { name: Some("Familie".into()), color: None })]);
        let (over, soon) = (at(12, "[Familie] Elternabend"), at(20, "[Familie] Theater"));
        let gone = soon.id;
        let mut reflection = Reflection { target: WORK, ended: false, lang: None, paused: HashSet::new(), looks, events: vec![event(FAMILY, 12, "Elternabend"), event(FAMILY, 20, "Theater")], copies: vec![over, soon] };
        reflection.pause(|_, _| false);
        compare(reflection, "2027-01-15T00:00:00Z".parse().unwrap(), &mut upsert, &mut delete);
        assert!(upsert.is_empty());
        assert_eq!(delete.iter().map(|copy| copy.id).collect::<Vec<_>>(), [gone]);
    }

    #[test]
    fn copies_take_the_language_of_the_user() {
        let compared = |lang: &str, copies: Vec<Event>| {
            let (mut upsert, mut delete) = (vec![], vec![]);
            let lang = Some(Lang::try_from(lang.to_owned()).unwrap());
            compare(Reflection { target: WORK, ended: false, lang, paused: HashSet::new(), looks: HashMap::new(), events: vec![event(HOME, 20, "Therapie")], copies }, "2027-01-15T00:00:00Z".parse().unwrap(), &mut upsert, &mut delete);
            assert!(delete.is_empty());
            upsert
        };
        let title = |copies: &[Event]| copies.iter().map(|copy| copy.details.title.expose().to_owned()).collect::<Vec<_>>();
        let german = compared("de-AT", vec![]);
        assert_eq!(title(&german), ["Belegt"]);
        assert!(compared("de", german.clone()).is_empty());
        let english = compared("en-GB", german.clone());
        assert_eq!((title(&english), english[0].id), (vec!["Busy".into()], german[0].id));
        // What is over stays in the language it was written in, but a real title still goes.
        assert_eq!(title(&compared("en", vec![english[0].clone(), at(12, "Belegt")])), Vec::<String>::new());
        assert_eq!(title(&compared("en", vec![english[0].clone(), at(12, "Elternabend")])), ["Busy"]);
    }

    #[test]
    fn copies_take_the_color_of_their_sync() {
        let compared = |color: &str, copies: Vec<Event>| {
            let (mut upsert, mut delete) = (vec![], vec![]);
            let looks = HashMap::from([(FAMILY, Look { name: None, color: Some(color.into()) })]);
            // The first one has no colour to give.
            let events = vec![event(HOME, 20, "Therapie"), event(FAMILY, 20, "Elternabend"), event(FAMILY, 12, "Elternabend")];
            compare(Reflection { target: WORK, ended: false, lang: None, paused: HashSet::new(), looks, events, copies }, "2027-01-15T00:00:00Z".parse().unwrap(), &mut upsert, &mut delete);
            assert!(delete.is_empty());
            upsert
        };
        let made = compared("gray", vec![]);
        assert_eq!((made.len(), made[0].details.color.as_deref()), (1, Some("gray")));
        assert!(compared("gray", made.clone()).is_empty());
        let changed = compared("red", made.clone());
        assert_eq!((changed.len(), changed[0].id, changed[0].details.color.as_deref()), (1, made[0].id, Some("red")));
        // What is over stays.
        assert_eq!(compared("gray", vec![at(12, TITLE), made[0].clone()]).len(), 0);
    }
}
