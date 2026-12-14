// Copyright (C) Gear Technologies Inc.
// SPDX-License-Identifier: GPL-3.0-or-later WITH Classpath-exception-2.0

extern crate alloc;

use crate::Command;
use alloc::{sync::Arc, task::Wake};
use core::{
    pin::Pin,
    task::{Context, Waker},
};
use futures::{
    future::FusedFuture,
    join, select_biased,
    stream::{FuturesUnordered, StreamExt},
};
use gstd::{ActorId, debug, exec, msg, prelude::*, static_mut};

static mut DEMO_ASYNC: ActorId = ActorId::new([0u8; 32]);
static mut DEMO_PING: ActorId = ActorId::new([0u8; 32]);
static mut RETAINED_WAITS: Vec<msg::MessageFuture> = Vec::new();

struct RegisterOnDrop(ActorId, &'static [u8]);

impl Wake for RegisterOnDrop {
    fn wake(self: Arc<Self>) {
        panic!("retained request should not receive a reply during teardown");
    }
}

impl Drop for RegisterOnDrop {
    fn drop(&mut self) {
        let wait = msg::send_bytes_with_gas_for_reply(self.0, self.1, 100_000_000, 0, 0)
            .expect("send during teardown");
        unsafe { static_mut!(RETAINED_WAITS).push(wait) };
    }
}

#[unsafe(no_mangle)]
extern "C" fn init() {
    let (demo_async, demo_ping) = msg::load().expect("Failed to load destination");
    unsafe {
        DEMO_ASYNC = demo_async;
        DEMO_PING = demo_ping;
    }
}

enum Dest {
    Async,
    Ping,
}

#[gstd::async_main]
async fn main() {
    let command = msg::load().expect("Failed to load command");
    let source = msg::source();

    let send_fut = |dest: Dest| {
        let (destination, payload) = match dest {
            Dest::Async => (unsafe { DEMO_ASYNC }, vec![0]), // demo_async::Command::Common
            Dest::Ping => (unsafe { DEMO_PING }, b"PING".to_vec()),
        };

        msg::send_bytes_for_reply(destination, payload, 0, 0).expect("Failed to send message")
    };

    match command {
        // Directly using stream from futures unordered
        // to step through each future ready
        Command::Unordered => {
            debug!("UNORDERED: Before any sending");

            let requests = vec![send_fut(Dest::Async), send_fut(Dest::Ping)];
            let mut unordered: FuturesUnordered<_> = requests.into_iter().collect();

            debug!("Before any polls");

            let first = unordered.next().await;
            msg::send_bytes(
                source,
                first.expect("Infallible").expect("Received error reply"),
                0,
            )
            .expect("Failed to send message");

            debug!("First (from demo_ping) done");

            let second = unordered.next().await;
            msg::send_bytes(
                source,
                second.expect("Infallible").expect("Received error reply"),
                0,
            )
            .expect("Failed to send message");

            debug!("Second (from demo_async) done");
        }
        // Using select! macro to wait for first future ready
        Command::Select => {
            debug!("SELECT: Before any sending");

            select_biased! {
                res = send_fut(Dest::Async) => {
                    debug!("Received msg from demo_async");
                    msg::send_bytes(source, res.expect("Received error reply"), 0).expect("Failed to send message");
                },
                res = send_fut(Dest::Ping) => {
                    debug!("Received msg from demo_ping");
                    msg::send_bytes(source, res.expect("Received error reply"), 0).expect("Failed to send message");
                },
            };

            debug!("Finish after select");
        }
        // Using join! macros to wait all features ready
        Command::Join => {
            debug!("JOIN: Before any sending");

            let res = join!(send_fut(Dest::Async), send_fut(Dest::Ping));

            debug!("Finish after join");

            let mut r1 = res.0.expect("Received error reply");
            let mut r2 = res.1.expect("Received error reply");

            let mut res = Vec::with_capacity(r1.len() + r2.len());

            res.append(&mut r1);
            res.append(&mut r2);

            msg::send_bytes(source, res, 0).expect("Failed to send message");
        }
        Command::CancelAndContinue => {
            let cancelled = msg::send_bytes_with_gas_for_reply(
                source,
                b"cancelled",
                100_000_000,
                0,
                1_000_000_000,
            )
            .expect("send")
            .handle_reply(|| {
                assert_eq!(msg::load_bytes().expect("read reply"), b"late");
                msg::send_bytes(msg::source(), b"hook ran", 0).expect("notify caller");
            })
            .expect("register hook");
            let mut cancelled = cancelled.exactly(Some(2)).expect("set deadline");

            let sibling = msg::send_bytes_with_gas_for_reply_as::<_, u32>(
                source,
                b"sibling",
                100_000_000,
                0,
                0,
            )
            .expect("send")
            .exactly(Some(8))
            .expect("set deadline");
            cancelled.waiting_reply_to = sibling.waiting_reply_to;
            drop(cancelled);
            assert_eq!(sibling.await.expect("decode sibling reply"), 42);
        }
        Command::FinishWithPendingReply { through_signal } => {
            let retained = msg::send_bytes_with_gas_for_reply(
                source,
                b"retained",
                100_000_000,
                0,
                1_000_000_000,
            )
            .expect("send")
            .handle_reply(|| {
                msg::send_bytes(msg::source(), b"retained hook ran", 0).expect("notify caller");
            })
            .expect("register hook");
            let mut second =
                msg::send_bytes_with_gas_for_reply(source, b"second", 100_000_000, 0, 0)
                    .expect("send second request");
            let waker = Waker::from(Arc::new(RegisterOnDrop(source, b"reentrant")));
            assert!(
                Pin::new(&mut second)
                    .poll(&mut Context::from_waker(&waker))
                    .is_pending()
            );
            drop(waker);
            unsafe { static_mut!(RETAINED_WAITS).extend([retained, second]) };
            let guard = RegisterOnDrop(source, b"critical");
            gstd::critical::set_hook(move || {
                assert!(through_signal, "unexpected hook for {:?}", guard.0);
            });
            if through_signal {
                exec::sleep_for(1).await;
                panic!("finish through signal");
            }
        }
        Command::CheckRetainedWait => {
            let waits = unsafe { mem::take(static_mut!(RETAINED_WAITS)) };
            assert_eq!(waits.len(), 4);
            assert!(waits.iter().all(FusedFuture::is_terminated));
        }
    }

    msg::reply_bytes(msg::id(), 0).expect("Failed to send reply");
}
