use std::{
    borrow::Borrow,
    hash::Hash,
    sync::{Arc, OnceLock},
};

use dashmap::DashMap;
use foldhash::fast::RandomState;

pub(crate) struct Memo<Key, Value>(DashMap<Key, Value, RandomState>);

impl<Key: Eq + Hash, Value> Default for Memo<Key, Value> {
    fn default() -> Self {
        Self(DashMap::default())
    }
}

impl<Key: Clone + Eq + Hash, Value: Clone> Memo<Key, Value> {
    pub(crate) fn get<Query>(&self, key: &Query) -> Option<Value>
    where
        Key: Borrow<Query>,
        Query: Eq + Hash + ?Sized,
    {
        self.0.get(key).map(|entry| entry.value().clone())
    }

    pub(crate) fn insert(&self, key: Key, value: Value) {
        self.0.insert(key, value);
    }

    pub(crate) fn entries(&self) -> impl Iterator<Item = (Key, Value)> {
        self.0
            .iter()
            .map(|entry| (entry.key().clone(), entry.value().clone()))
    }

    pub(crate) fn keys(&self) -> impl Iterator<Item = Key> {
        self.0.iter().map(|entry| entry.key().clone())
    }

    pub(crate) fn values(&self) -> impl Iterator<Item = Value> {
        self.0.iter().map(|entry| entry.value().clone())
    }

    pub(crate) fn try_get_or_insert<Query, Failure>(
        &self,
        key: &Query,
        compute: impl FnOnce() -> Result<Value, Failure>,
    ) -> Result<Value, Failure>
    where
        Key: Borrow<Query>,
        Query: Eq + Hash + ToOwned<Owned = Key> + ?Sized,
    {
        if let Some(value) = self.get(key) {
            return Ok(value);
        }

        let value = compute()?;

        Ok(self.0.entry(key.to_owned()).or_insert(value).clone())
    }

    pub(crate) fn retained(self: &Arc<Self>, is_kept: impl Fn(&Key, &Value) -> bool) -> Arc<Self> {
        if self
            .0
            .iter()
            .all(|entry| is_kept(entry.key(), entry.value()))
        {
            return Arc::clone(self);
        }

        Arc::new(self.copied(is_kept))
    }

    /// Unlike [`Self::retained`], this never shares values that either one computes later.
    pub(crate) fn copied(&self, is_kept: impl Fn(&Key, &Value) -> bool) -> Self {
        let kept = Self::default();

        for entry in &self.0 {
            if is_kept(entry.key(), entry.value()) {
                kept.insert(entry.key().clone(), entry.value().clone());
            }
        }

        kept
    }
}

pub(crate) struct Shared<Key, Value>(Memo<Key, Arc<OnceLock<Value>>>);

impl<Key: Eq + Hash, Value> Default for Shared<Key, Value> {
    fn default() -> Self {
        Self(Memo::default())
    }
}

impl<Key: Clone + Eq + Hash, Value: Clone> Shared<Key, Value> {
    pub(crate) fn contains<Query>(&self, key: &Query) -> bool
    where
        Key: Borrow<Query>,
        Query: Eq + Hash + ?Sized,
    {
        self.0.get(key).is_some_and(|value| value.get().is_some())
    }

    pub(crate) fn insert(&self, key: Key, value: Value) {
        self.0.insert(key, Arc::new(OnceLock::from(value)));
    }

    pub(crate) fn entries(&self) -> impl Iterator<Item = (Key, Value)> {
        self.0
            .entries()
            .filter_map(|(key, value)| Some((key, value.get()?.clone())))
    }

    pub(crate) fn get_or_insert<Query>(&self, key: &Query, compute: impl FnOnce() -> Value) -> Value
    where
        Key: Borrow<Query>,
        Query: Eq + Hash + ToOwned<Owned = Key> + ?Sized,
    {
        let value = match self.0.get(key) {
            Some(value) => value,
            None => Arc::clone(&self.0.0.entry(key.to_owned()).or_default()),
        };

        value.get_or_init(compute).clone()
    }
}
