use std::{
    collections::HashMap,
    hash::Hash,
    sync::{Arc, Mutex, PoisonError},
};

pub(crate) struct Derived<Key, Input, Output>(Mutex<HashMap<Key, (Input, Arc<Output>)>>);

impl<Key, Input, Output> Default for Derived<Key, Input, Output> {
    fn default() -> Self {
        Self(Mutex::default())
    }
}

impl<Key: Eq + Hash, Input: Eq, Output> Derived<Key, Input, Output> {
    pub(crate) fn get<Failure>(
        &self,
        key: Key,
        input: Input,
        compute: impl FnOnce(&Input) -> Result<Output, Failure>,
    ) -> Result<Arc<Output>, Failure> {
        let mut entries = self.0.lock().unwrap_or_else(PoisonError::into_inner);

        if let Some((known, output)) = entries.get(&key)
            && *known == input
        {
            return Ok(Arc::clone(output));
        }

        let output = Arc::new(compute(&input)?);
        entries.insert(key, (input, Arc::clone(&output)));

        Ok(output)
    }
}
