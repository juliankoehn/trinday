//! Calendar rules without I/O. The server and, as WebAssembly, the user interface run the same code.

mod edit;
mod event;
mod merge;
mod recur;
#[cfg(target_arch = "wasm32")]
mod wasm;

pub use edit::{Changes, Edit, Scope, change, create, remove};
pub use event::{Details, Error, Event, Exception, Text, When, validate};
pub use merge::{Merged, merge};
pub use recur::{Occurrence, expand};
