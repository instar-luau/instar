use cxx::SharedPtr;

use super::bridge::native;

/// Progress of a check, and the means to stop it or other work from another thread.
#[derive(Clone)]
pub struct Monitor(pub(crate) SharedPtr<native::Monitor>);

impl Monitor {
    /// Makes the work stop soon.
    pub fn cancel(&self) {
        self.0.cancel();
    }

    /// Returns whether the work has to stop.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.0.is_cancelled()
    }

    /// Returns how many modules are checked, and how many there are.
    #[must_use]
    pub fn progress(&self) -> (usize, usize) {
        (self.0.completed(), self.0.total())
    }
}

impl Default for Monitor {
    fn default() -> Self {
        Self(native::monitor())
    }
}
