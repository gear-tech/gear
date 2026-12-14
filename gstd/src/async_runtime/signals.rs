// This file is part of Gear.

// Copyright (C) 2021-2025 Gear Technologies Inc.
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

//! Module for signal-management and waking concrete message based on reply
//! received.

use crate::{MessageId, prelude::Vec};
use core::task::{Context, Waker};
use gear_core_errors::ReplyCode;
use hashbrown::HashMap;

pub type Payload = Vec<u8>;

#[derive(Debug)]
pub(crate) enum ReplyPoll {
    None,
    Pending,
    Some((Payload, ReplyCode)),
}

pub(super) struct WakeSignal {
    pub(super) message_id: MessageId,
    payload: Option<(Payload, ReplyCode)>,
    waker: Option<Waker>,
}

pub(crate) struct ReplyRegistration(MessageId);

impl ReplyRegistration {
    pub(crate) fn id(&self) -> MessageId {
        self.0
    }

    pub(crate) fn set_lock(&self, lock: super::Lock) {
        if let Some(owner) = super::signals().owner(self.0) {
            super::locks().lock(owner, self.0, lock);
        }
    }
}

impl Drop for ReplyRegistration {
    fn drop(&mut self) {
        super::discard_reply(self.0);
    }
}

pub(crate) struct WakeSignals {
    signals: HashMap<MessageId, WakeSignal>,
}

impl WakeSignals {
    pub fn new() -> Self {
        Self {
            signals: HashMap::new(),
        }
    }

    pub(crate) fn register_signal(&mut self, waiting_reply_to: MessageId) -> ReplyRegistration {
        let message_id = crate::msg::id();

        self.signals.insert(
            waiting_reply_to,
            WakeSignal {
                message_id,
                payload: None,
                waker: None,
            },
        );

        crate::async_runtime::locks().lock(message_id, waiting_reply_to, Default::default());
        ReplyRegistration(waiting_reply_to)
    }

    pub(crate) fn owner(&self, reply_to: MessageId) -> Option<MessageId> {
        self.signals.get(&reply_to).map(|signal| signal.message_id)
    }

    pub fn waits_for(&self, reply_to: MessageId) -> bool {
        self.signals.contains_key(&reply_to)
    }

    pub(super) fn take(&mut self, reply_to: MessageId) -> Option<WakeSignal> {
        self.signals.remove(&reply_to)
    }
}

pub(crate) fn poll_reply(reply_to: MessageId, cx: &Context<'_>) -> ReplyPoll {
    let Some(signal) = super::signals().signals.get_mut(&reply_to) else {
        return ReplyPoll::None;
    };
    if let Some(payload) = signal.payload.take() {
        super::signals().take(reply_to);
        return ReplyPoll::Some(payload);
    }
    if signal
        .waker
        .as_ref()
        .is_some_and(|w| w.will_wake(cx.waker()))
    {
        return ReplyPoll::Pending;
    }

    // Both cloning and dropping a waker can re-enter the registry.
    let waker = cx.waker().clone();
    let Some(signal) = super::signals().signals.get_mut(&reply_to) else {
        return ReplyPoll::None;
    };
    let previous = signal.waker.replace(waker);
    drop(previous);
    ReplyPoll::Pending
}

pub(super) fn record_reply() {
    let reply_to = crate::msg::reply_to().expect("Shouldn't be called with incorrect context");
    let delivery = super::signals().signals.get_mut(&reply_to).map(|signal| {
        signal.payload = Some((
            crate::msg::load_bytes().expect("Failed to load bytes"),
            crate::msg::reply_code().expect("Shouldn't be called with incorrect context"),
        ));
        (signal.message_id, signal.waker.take())
    });
    if let Some((owner, waker)) = delivery {
        if let Some(waker) = waker {
            waker.wake();
        }
        crate::exec::wake(owner).expect("Failed to wake the message");
    } else {
        crate::debug!(
            "A message has received a reply though it wasn't to receive one, or a processed message has received a reply"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replacing_waker_retires_only_its_captured_registration() {
        struct Capture {
            sibling: ReplyRegistration,
            pending: MessageId,
        }

        impl Drop for Capture {
            fn drop(&mut self) {
                assert!(super::super::signals().waits_for(self.pending));
            }
        }

        let first = MessageId::from(1);
        let second = MessageId::from(2);
        let owner = MessageId::from(3);
        for id in [first, second] {
            super::super::signals().signals.insert(
                id,
                WakeSignal {
                    message_id: owner,
                    payload: None,
                    waker: None,
                },
            );
        }

        let capture = Capture {
            sibling: ReplyRegistration(first),
            pending: second,
        };
        let waker =
            waker_fn::waker_fn(move || panic!("unexpected wake: {:?}", capture.sibling.id()));
        assert!(matches!(
            poll_reply(second, &Context::from_waker(&waker)),
            ReplyPoll::Pending
        ));
        drop(waker);
        assert!(super::super::signals().waits_for(first));
        assert!(matches!(
            poll_reply(second, &Context::from_waker(Waker::noop())),
            ReplyPoll::Pending
        ));
        assert!(!super::super::signals().waits_for(first));
        assert_eq!(super::super::signals().owner(second), Some(owner));
        drop(ReplyRegistration(second));
        assert!(!super::super::signals().waits_for(second));
    }
}
