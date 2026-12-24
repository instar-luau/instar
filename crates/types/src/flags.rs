use std::{
    collections::BTreeMap,
    sync::{Arc, PoisonError, RwLock, RwLockReadGuard, Weak},
};

use instar_project::Flag;

use super::{Error, bridge::native};

pub(crate) type Flags = BTreeMap<String, Flag>;

static ACTIVE: RwLock<Weak<Flags>> = RwLock::new(Weak::new());

pub(crate) fn keep() -> RwLockReadGuard<'static, Weak<Flags>> {
    ACTIVE.read().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) fn hold(flags: &Flags) -> Result<Arc<Flags>, Error> {
    let mut active = ACTIVE.write().unwrap_or_else(PoisonError::into_inner);

    if let Some(held) = active.upgrade() {
        return if *held == *flags {
            Ok(held)
        } else {
            Err(Error::Flags)
        };
    }

    let settings: Vec<_> = flags
        .iter()
        .map(|(name, flag)| match *flag {
            Flag::Boolean(is_enabled) => native::Setting {
                name,
                is_boolean: true,
                value: i32::from(is_enabled),
            },

            Flag::Integer(value) => native::Setting {
                name,
                is_boolean: false,
                value,
            },
        })
        .collect();

    native::set_flags(&settings)?;

    let held = Arc::new(flags.clone());
    *active = Arc::downgrade(&held);

    Ok(held)
}
