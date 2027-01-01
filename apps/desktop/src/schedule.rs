//! Waits for the moments the user interface worked out. It knows nothing about calendars.

use std::path::PathBuf;
use std::sync::{Condvar, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Deserialize;

/// Times are milliseconds since 1970. No `Debug`, because it carries event content.
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Reminder {
    /// Names the date in the user interface.
    pub key: String,
    pub at: i64,
    pub ends_at: i64,
    pub title: String,
    pub body: String,
    pub join: Option<Join>,
}

#[derive(Clone, Deserialize)]
pub struct Join {
    pub label: String,
    pub url: String,
}

/// Clocks stop during standby, so the wall clock is read again after at most this long.
const CHECK: Duration = Duration::from_secs(10);

#[derive(Default)]
struct State {
    reminders: Vec<Reminder>,
    /// Everything up to here was handled, also by an earlier run. Unset until the first plan arrives.
    done: Option<i64>,
}

pub struct Schedule {
    state: Mutex<State>,
    changed: Condvar,
    file: PathBuf,
}

/// A missed reminder stays useful for a moment, above all for events without a length.
const LINGER: i64 = 15 * 60_000;

impl Reminder {
    /// When its notification has no use anymore.
    pub fn until(&self) -> i64 {
        self.ends_at.max(self.at) + LINGER
    }
}

/// What became due after `done`, without events that are over.
fn due(reminders: &[Reminder], done: i64, now: i64) -> Vec<Reminder> {
    let over = |r: &Reminder| r.ends_at.max(r.at + 60_000) <= now;
    let mut due: Vec<_> = reminders.iter().filter(|r| r.at > done && r.at <= now && !over(r)).cloned().collect();
    due.sort_by_key(|r| r.at);
    due
}

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_millis() as i64)
}

impl Schedule {
    pub fn new(file: PathBuf) -> Self {
        Self { state: Mutex::default(), changed: Condvar::new(), file }
    }

    pub fn plan(&self, reminders: Vec<Reminder>) {
        let mut state = self.state.lock().unwrap();
        let saved = || std::fs::read_to_string(&self.file).ok()?.trim().parse().ok();
        // A clock that was set back must not silence reminders.
        let done = state.done.or_else(saved).unwrap_or_else(now).min(now());
        *state = State { reminders, done: Some(done) };
        self.save(done);
        self.changed.notify_all();
    }

    /// Remembers what was handled for the next run.
    pub fn close(&self) {
        if let Some(done) = self.state.lock().unwrap().done {
            self.save(done);
        }
    }

    fn save(&self, done: i64) {
        if let Some(folder) = self.file.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        let _ = std::fs::write(&self.file, done.to_string());
    }

    /// Calls `show` for each reminder when it is due, and `tidy` with the time at least every ten seconds. Never returns.
    pub fn run(&self, show: impl Fn(Reminder), tidy: impl Fn(i64)) -> ! {
        let mut state = self.state.lock().unwrap();
        loop {
            let mut wait = CHECK;
            if let Some(done) = state.done {
                let now = now();
                let found = due(&state.reminders, done, now);
                state.done = Some(now);
                if !found.is_empty() {
                    self.save(now);
                }
                if let Some(next) = state.reminders.iter().map(|r| r.at).filter(|at| *at > now).min() {
                    wait = wait.min(Duration::from_millis((next - now) as u64));
                }
                found.into_iter().for_each(&show);
            }
            state = self.changed.wait_timeout(state, wait).unwrap().0;
            drop(state);
            tidy(now());
            state = self.state.lock().unwrap();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reminder(key: &str, at: i64, ends_at: i64) -> Reminder {
        Reminder { key: key.into(), at, ends_at, title: String::new(), body: String::new(), join: None }
    }
    fn keys(found: Vec<Reminder>) -> Vec<String> {
        found.into_iter().map(|r| r.key).collect()
    }
    const MINUTE: i64 = 60_000;

    #[test]
    fn each_moment_is_due_once_and_in_order() {
        let all = [reminder("later", 20 * MINUTE, 90 * MINUTE), reminder("b", 10 * MINUTE, 90 * MINUTE), reminder("a", 9 * MINUTE, 90 * MINUTE)];
        assert_eq!(keys(due(&all, 8 * MINUTE, 10 * MINUTE)), ["a", "b"]);
        assert!(due(&all, 10 * MINUTE, 11 * MINUTE).is_empty());
    }
    #[test]
    fn after_standby_running_events_are_shown_and_past_ones_are_not() {
        let all = [reminder("over", MINUTE, 30 * MINUTE), reminder("running", 20 * MINUTE, 90 * MINUTE)];
        assert_eq!(keys(due(&all, 0, 60 * MINUTE)), ["running"]);
    }
    #[test]
    fn an_event_without_length_still_reminds_at_its_start() {
        assert_eq!(keys(due(&[reminder("now", MINUTE, MINUTE)], 0, MINUTE + 50)), ["now"]);
    }
    #[test]
    fn a_notification_outlives_its_event_by_a_moment() {
        assert_eq!(reminder("meeting", 0, 30 * MINUTE).until(), 45 * MINUTE);
        assert_eq!(reminder("without length", MINUTE, MINUTE).until(), 16 * MINUTE);
    }
    #[test]
    fn a_moment_that_passed_before_the_event_was_created_is_skipped() {
        let folder = std::env::temp_dir().join(format!("calendar-schedule-{}", std::process::id()));
        let schedule = Schedule::new(folder.join("reminded"));
        schedule.plan(vec![]);
        let done = schedule.state.lock().unwrap().done.unwrap();
        schedule.plan(vec![reminder("past", done - 1, done + MINUTE)]);
        assert!(due(&schedule.state.lock().unwrap().reminders, done, done + 5).is_empty());
        let next_run = Schedule::new(folder.join("reminded"));
        next_run.plan(vec![]);
        assert_eq!(next_run.state.lock().unwrap().done, Some(done));
        std::fs::remove_dir_all(folder).unwrap();
    }
}
