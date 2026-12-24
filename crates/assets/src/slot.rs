use std::{
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

use super::Error;

const RETRY_DELAY: Duration = Duration::from_mins(1);

pub(crate) struct Slot<Value>(Mutex<State<Value>>);

enum State<Value> {
    Empty,
    Ready(Arc<Value>),
    Failed(Instant, Arc<Error>),
}

impl<Value> Default for Slot<Value> {
    fn default() -> Self {
        Self(Mutex::new(State::Empty))
    }
}

impl<Value> Slot<Value> {
    pub(crate) fn get(
        &self,
        load: impl FnOnce() -> Result<Value, Error>,
    ) -> Result<Arc<Value>, Error> {
        let mut state = self.0.lock().unwrap_or_else(PoisonError::into_inner);

        match &*state {
            State::Ready(value) => return Ok(Arc::clone(value)),

            State::Failed(time, error) if time.elapsed() < RETRY_DELAY => {
                return Err(Error::Earlier(Arc::clone(error)));
            }

            State::Empty | State::Failed(..) => {}
        }

        match load() {
            Ok(value) => {
                let value = Arc::new(value);
                *state = State::Ready(Arc::clone(&value));

                Ok(value)
            }

            Err(error) => {
                let error = Arc::new(error);
                *state = State::Failed(Instant::now(), Arc::clone(&error));

                Err(Error::Earlier(error))
            }
        }
    }
}
