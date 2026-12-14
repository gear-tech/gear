// Copyright (C) Gear Technologies Inc.
// SPDX-License-Identifier: GPL-3.0-or-later WITH Classpath-exception-2.0

use crate::MessageId;
use alloc::boxed::Box;
use hashbrown::{HashMap, hash_map::Entry};

pub(crate) struct HooksMap(HashMap<MessageId, Box<dyn FnOnce()>>);

impl HooksMap {
    pub fn new() -> Self {
        Self(HashMap::new())
    }

    /// Register a reply hook, returning it untouched if a hook already exists.
    pub(crate) fn try_register<F: FnOnce() + 'static>(
        &mut self,
        mid: MessageId,
        f: F,
    ) -> Result<(), F> {
        match self.0.entry(mid) {
            Entry::Vacant(entry) => {
                entry.insert(Box::new(f));
                Ok(())
            }
            Entry::Occupied(_) => Err(f),
        }
    }

    pub(crate) fn take(&mut self, message_id: MessageId) -> Option<Box<dyn FnOnce()>> {
        self.0.remove(&message_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::rc::Rc;

    #[test]
    fn duplicate_hook_returns_its_captures_and_keeps_the_original() {
        let mut hooks = HooksMap::new();
        let id = MessageId::from(1);
        let original = Rc::new(());
        let rejected = Rc::new(());
        let captured = original.clone();
        assert!(hooks.try_register(id, move || drop(captured)).is_ok());

        let captured = rejected.clone();
        let duplicate = hooks
            .try_register(id, move || drop(captured))
            .expect_err("keep the original hook");
        assert_eq!(Rc::strong_count(&rejected), 2);
        drop(duplicate);
        assert_eq!(Rc::strong_count(&rejected), 1);
        assert_eq!(Rc::strong_count(&original), 2);
        hooks.take(id).expect("original hook")();
        assert_eq!(Rc::strong_count(&original), 1);
    }
}
