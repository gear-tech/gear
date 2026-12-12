// This file is part of Gear.

// Copyright (C) 2023-2025 Gear Technologies Inc.
// SPDX-License-Identifier: GPL-3.0-or-later WITH Classpath-exception-2.0

// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.

// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See the
// GNU General Public License for more details.

// You should have received a copy of the GNU General Public License
// along with this program. If not, see <https://www.gnu.org/licenses/>.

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
