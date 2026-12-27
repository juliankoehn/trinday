//! Calendar rules without I/O. The server and, as WebAssembly, the user interface run the same code.

mod booking;
mod edit;
mod event;
mod guests;
mod ical;
mod invite;
mod meeting;
mod merge;
mod plan;
mod recur;
mod resource;
pub mod share;
#[cfg(target_arch = "wasm32")]
mod wasm;

pub use booking::{Agreed, Answered, Ask, Choices, Companion, Hours, Lang, Offer, Place, PlaceKind, Question, QuestionKind, Schedule, Travel, Visitor, is_link, moments, slots, slots_among, taken, taken_at, valid_slug, wall_clock};
pub use invite::{Invitation, Reply, read_reply};
pub use edit::{Changes, Edit, Scope, change, create, date_of, remove};
pub use event::{Details, Error, Event, Exception, Lock, Task, Text, When, valid_color, valid_reminders, valid_zone, validate};
pub use guests::{Answer, Guest, Owner, Person, has_guests, only_answers, respond, settle, valid_email, without_answers};
pub use ical::{CALL, COPY, Ical, ical};
pub use meeting::{Call, Meeting, Service, meeting};
pub use merge::{Merged, merge};
pub use plan::{Feature, Interval, Plan, Set};
pub use resource::{Component, Property, Reading, parse, read, same_content, windows_name, with_local, write, zone_named};
pub use recur::{Occurrence, busy, original_at, busy_with_title, convert, Reminder, expand, reminders};
