use std::sync::{PoisonError, RwLock, RwLockReadGuard};

use eyre::{Result, WrapErr as _};

static REPLACEMENTS: RwLock<()> = RwLock::new(());

pub(crate) fn listen(status: i32, notify: impl Fn() + Send + 'static) -> Result<()> {
    ctrlc::set_handler(move || {
        let _replacements = REPLACEMENTS.write().unwrap_or_else(PoisonError::into_inner);
        notify();

        // SAFETY: This only ends the process. It skips the cleanup of native code, which other
        // threads are still running.
        unsafe { libc::_exit(status) }
    })
    .wrap_err("Could not listen for interrupts.")
}

pub(crate) fn delay() -> RwLockReadGuard<'static, ()> {
    REPLACEMENTS.read().unwrap_or_else(PoisonError::into_inner)
}
