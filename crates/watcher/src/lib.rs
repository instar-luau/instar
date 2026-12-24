//! Notices changes in the files that a project reads.

mod watcher;

pub use self::watcher::{Change, Error, Watcher};
