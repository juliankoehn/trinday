//! Calendar rules without I/O. The server and, as WebAssembly, the user interface run the same code.

mod edit;
mod event;
mod ical;
mod meeting;
mod merge;
mod recur;
#[cfg(target_arch = "wasm32")]
mod wasm;

pub use edit::{Changes, Edit, Scope, change, create, remove};
pub use event::{Details, Error, Event, Exception, Task, Text, When, valid_color, valid_reminders, validate};
pub use ical::{Ical, ical};
pub use meeting::{Meeting, Service, meeting};
pub use merge::{Merged, merge};
pub use recur::{Occurrence, convert, Reminder, expand, reminders};
