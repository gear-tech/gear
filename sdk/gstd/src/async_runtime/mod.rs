// Copyright (C) Gear Technologies Inc.
// SPDX-License-Identifier: GPL-3.0-or-later WITH Classpath-exception-2.0

mod futures;
mod locks;
mod signals;

#[cfg(not(feature = "ethexe"))]
mod reply_hooks;

pub use self::futures::message_loop;
pub(crate) use locks::Lock;
pub(crate) use signals::{ReplyPoll, ReplyRegistration, poll_reply};

#[cfg(not(feature = "ethexe"))]
pub(crate) use reply_hooks::HooksMap;

use self::futures::FuturesMap;
use hashbrown::HashMap;
use locks::LocksMap;
use signals::WakeSignals;

#[cfg(not(feature = "ethexe"))]
use crate::critical;

static mut FUTURES: Option<FuturesMap> = None;

pub(crate) fn futures() -> &'static mut FuturesMap {
    unsafe { crate::static_mut!(FUTURES).get_or_insert_with(HashMap::new) }
}

static mut SIGNALS: Option<WakeSignals> = None;

pub(crate) fn signals() -> &'static mut WakeSignals {
    unsafe { crate::static_mut!(SIGNALS).get_or_insert_with(WakeSignals::new) }
}

static mut LOCKS: Option<LocksMap> = None;

pub(crate) fn locks() -> &'static mut LocksMap {
    unsafe { crate::static_mut!(LOCKS).get_or_insert_with(LocksMap::default) }
}

#[cfg(not(feature = "ethexe"))]
static mut REPLY_HOOKS: Option<HooksMap> = None;

#[cfg(not(feature = "ethexe"))]
pub(crate) fn reply_hooks() -> &'static mut HooksMap {
    unsafe { crate::static_mut!(REPLY_HOOKS).get_or_insert_with(HooksMap::new) }
}

pub(crate) fn discard_reply(reply_to: crate::MessageId) {
    if let Some(signal) = signals().take(reply_to) {
        locks().remove(signal.message_id, reply_to);
        drop(signal);
    }
}

fn finish_task(msg_id: crate::MessageId) {
    // Destructors may access the runtime; run them after detaching the task.
    let task = futures().remove(&msg_id);
    drop(task);

    drain_replies(msg_id);
}

fn drain_replies(msg_id: crate::MessageId) {
    // Dropping a stored waker can register more replies under a fresh owner bucket.
    while let Some(ids) = locks().take_reply_ids(msg_id) {
        for reply_to in ids {
            discard_reply(reply_to);
        }
    }
}

/// Default reply handler.
pub fn handle_reply_with_hook() {
    signals::record_reply();

    // Execute reply hook (if it was registered)
    let replied_to =
        crate::msg::reply_to().expect("`gstd::handle_reply_with_hook()` called in wrong context");

    #[cfg(not(feature = "ethexe"))]
    if let Some(hook) = reply_hooks().take(replied_to) {
        hook();
    }

    #[cfg(feature = "ethexe")]
    let _ = replied_to;
}

/// Default signal handler.
#[cfg(not(feature = "ethexe"))]
pub fn handle_signal() {
    let msg_id = crate::msg::signal_from().expect(
        "`gstd::async_runtime::handle_signal()` must be called only in `handle_signal` entrypoint",
    );

    critical::take_and_execute();

    finish_task(msg_id);
    // Sends during signal cleanup belong to the signal dispatch, not the failed task.
    drain_replies(crate::msg::id());
}
