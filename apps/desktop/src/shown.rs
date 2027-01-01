//! The notifications that are still in the list of the desktop, so they can be taken back.

/// GNOME drops every notification of an app once the connection that sent its first one closes.
/// So `T`, which holds that connection, is kept until nothing is shown anymore.
pub struct Shown<T> {
    live: Vec<Entry<T>>,
    spent: Vec<T>,
    last: u64,
}

struct Entry<T> {
    id: u64,
    until: i64,
    item: T,
}

impl<T> Default for Shown<T> {
    fn default() -> Self {
        Self { live: Vec::new(), spent: Vec::new(), last: 0 }
    }
}

impl<T> Shown<T> {
    pub fn add(&mut self, until: i64, item: T) -> u64 {
        self.last += 1;
        self.live.push(Entry { id: self.last, until, item });
        self.last
    }

    /// The desktop says it is gone, because someone clicked or dismissed it.
    pub fn gone(&mut self, id: u64) {
        self.retire(|entry| entry.id == id, |_| {});
    }

    /// Calls `close` for what has no use at `now`.
    pub fn close_past(&mut self, now: i64, close: impl FnMut(&T)) {
        self.retire(|entry| entry.until <= now, close);
    }

    pub fn close_all(&mut self, close: impl FnMut(&T)) {
        self.retire(|_| true, close);
    }

    fn retire(&mut self, which: impl Fn(&Entry<T>) -> bool, mut close: impl FnMut(&T)) {
        for entry in self.live.extract_if(.., |entry| which(entry)) {
            close(&entry.item);
            self.spent.push(entry.item);
        }
        if self.live.is_empty() {
            self.spent.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use super::*;

    fn closed(run: impl FnOnce(&mut dyn FnMut(&Rc<str>))) -> Vec<String> {
        let mut names = Vec::new();
        run(&mut |item| names.push(item.to_string()));
        names
    }

    #[test]
    fn only_what_is_past_is_closed_and_only_once() {
        let mut shown = Shown::default();
        shown.add(10, Rc::from("over"));
        shown.add(20, Rc::from("ahead"));
        assert_eq!(closed(|close| shown.close_past(10, close)), ["over"]);
        assert!(closed(|close| shown.close_past(11, close)).is_empty());
        assert_eq!(closed(|close| shown.close_all(close)), ["ahead"]);
    }

    #[test]
    fn what_someone_dismissed_is_not_closed_again() {
        let mut shown = Shown::default();
        let first = shown.add(10, Rc::from("dismissed"));
        shown.add(10, Rc::from("left"));
        shown.gone(first);
        assert_eq!(closed(|close| shown.close_all(close)), ["left"]);
    }

    #[test]
    fn the_first_connection_stays_until_nothing_is_shown() {
        let mut shown = Shown::default();
        let connection: Rc<str> = Rc::from("first");
        let first = shown.add(10, connection.clone());
        let second = shown.add(10, Rc::from("second"));
        shown.gone(first);
        assert_eq!(Rc::strong_count(&connection), 2);
        shown.gone(second);
        assert_eq!(Rc::strong_count(&connection), 1);
    }
}
