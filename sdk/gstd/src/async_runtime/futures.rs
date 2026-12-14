// Copyright (C) Gear Technologies Inc.
// SPDX-License-Identifier: GPL-3.0-or-later WITH Classpath-exception-2.0

//! Module for future-management.

#[cfg(not(feature = "ethexe"))]
use crate::critical;
use crate::{MessageId, prelude::Box};
use core::{
    future::Future,
    pin::Pin,
    task::{Context, Waker},
};
use futures::FutureExt;
use hashbrown::HashMap;

pub(crate) type FuturesMap = HashMap<MessageId, Task>;

type PinnedFuture = Pin<Box<dyn Future<Output = ()> + 'static>>;

/// Matches a task to a some message in order to avoid duplicate execution
/// of code that was running before the program was interrupted by `wait`.
pub struct Task {
    waker: Waker,
    future: PinnedFuture,
    lock_exceeded: bool,
}

impl Task {
    fn new<F>(future: F) -> Self
    where
        F: Future<Output = ()> + 'static,
    {
        Self {
            waker: waker_fn::waker_fn(|| {}),
            future: future.boxed_local(),
            lock_exceeded: false,
        }
    }

    pub(crate) fn set_lock_exceeded(&mut self) {
        self.lock_exceeded = true;
    }
}

/// The main asynchronous message handling loop.
///
/// Gear allows user and program interaction via
/// messages. This function is the entry point to run the asynchronous message
/// processing.
pub fn message_loop<F>(future: F)
where
    F: Future<Output = ()> + 'static,
{
    let msg_id = crate::msg::id();
    let task = super::futures().entry(msg_id).or_insert_with(|| {
        #[cfg(not(feature = "ethexe"))]
        {
            let system_reserve_amount = crate::Config::system_reserve();
            crate::exec::system_reserve_gas(system_reserve_amount)
                .expect("Failed to reserve gas for system signal");
        }
        Task::new(future)
    });

    if task.lock_exceeded {
        // Futures and locks for the message will be cleaned up by
        // the async_runtime::handle_signal function
        panic!(
            "Message 0x{} has exceeded lock ownership time",
            hex::encode(msg_id)
        );
    }

    let mut cx = Context::from_waker(&task.waker);

    if Pin::new(&mut task.future).poll(&mut cx).is_ready() {
        super::finish_task(msg_id);
        #[cfg(not(feature = "ethexe"))]
        if let Some(hook) = critical::take_hook() {
            drop(hook);
            super::drain_replies(msg_id);
        }
    } else {
        super::locks().wait(msg_id);
    }
}
