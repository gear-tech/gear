// Copyright (C) Gear Technologies Inc.
// SPDX-License-Identifier: GPL-3.0-or-later WITH Classpath-exception-2.0

extern crate alloc;

use crate::Command;
use alloc::{sync::Arc, task::Wake};
use core::{
    future::Future,
    pin::Pin,
    task::{Context, Poll, Waker},
};
use futures::future::{self, FusedFuture};
use gstd::{MessageId, exec, msg};

static mut TIMEOUT_MESSAGE_ID: Option<MessageId> = None;

struct BufferedReply;

impl Wake for BufferedReply {
    fn wake(self: Arc<Self>) {
        msg::send_bytes(msg::source(), b"buffered", 0).expect("confirm reply was buffered");
    }
}

#[gstd::async_main]
async fn main() {
    let cmd: Command = msg::load().expect("Failed to decode input");

    match cmd {
        Command::Wake => unsafe {
            if let Some(id) = TIMEOUT_MESSAGE_ID {
                exec::wake(id).expect("Failed to wake the message");
            }
        },
        Command::WaitLost(to) => {
            let wait = msg::send_bytes_for_reply(to, b"ping", 0, 0)
                .expect("send message failed")
                .up_to(Some(5))
                .expect("Invalid wait duration.");

            if let Err(e) = msg::send_bytes_for_reply(to, b"", 0, 0)
                .expect("send message failed")
                .up_to(Some(10))
                .expect("Invalid wait duration.")
                .await
            {
                if e.timed_out() {
                    let _ = msg::send(to, b"timeout", 0).expect("send message failed");
                } else {
                    panic!("timeout has not been triggered.")
                }
            }

            if let Err(e) = wait.await {
                if e.timed_out() {
                    msg::send(to, b"timeout2", 0).expect("send message failed");
                } else {
                    panic!("timeout has not been triggered.")
                }
            }

            msg::send(to, b"success", 0).expect("send message failed");
        }
        Command::SendTimeout(to, duration) => {
            unsafe { TIMEOUT_MESSAGE_ID = Some(msg::id()) };

            let mut wait = msg::send_bytes_for_reply(to, b"", 0, 0)
                .expect("send message failed")
                .up_to(Some(duration))
                .expect("Invalid wait duration.");
            let reply = (&mut wait).await;
            assert!(wait.is_terminated());

            if let Err(e) = reply {
                if e.timed_out() {
                    let _ = msg::send(to, b"timeout", 0).expect("send message failed");
                } else {
                    panic!("timeout has not been triggered.")
                }
            }
        }
        Command::PollBufferedReply(to, deadline, poll_after) => {
            let mut wait = msg::send_bytes_for_reply(to, b"ping", 0, 1_000_000_000)
                .expect("send message failed")
                .up_to(Some(deadline))
                .expect("Invalid wait duration.");
            assert_eq!(
                Pin::new(&mut wait).poll(&mut Context::from_waker(&Waker::from(Arc::new(
                    BufferedReply,
                )))),
                Poll::Pending,
            );

            exec::sleep_for(poll_after).await;
            let reply = (&mut wait).await;
            assert!(wait.is_terminated());
            match reply {
                Ok(payload) => msg::send_bytes(to, payload, 0).expect("send message failed"),
                Err(err) if err.timed_out() => {
                    msg::send_bytes(to, b"timeout", 0).expect("send message failed")
                }
                Err(err) => panic!("Unexpected reply error: {err:?}"),
            };
        }
        Command::JoinTimeout(to, duration_a, duration_b) => {
            // Join two waited messages, futures complete at
            // the same time when both of them are finished.
            let reply = {
                let (a, b) = future::join(
                    msg::send_bytes_for_reply(to, b"", 0, 0)
                        .expect("send message failed")
                        .up_to(Some(duration_a))
                        .expect("Invalid wait duration."),
                    msg::send_bytes_for_reply(to, b"", 0, 0)
                        .expect("send message failed")
                        .up_to(Some(duration_b))
                        .expect("Invalid wait duration."),
                )
                .await;

                a.and_then(|ra| b.map(|rb| (ra, rb)))
            };

            if let Err(e) = reply {
                if e.timed_out() {
                    let _ = msg::send(to, b"timeout", 0).expect("send message failed");
                } else {
                    panic!("timeout has not been triggered.")
                }
            }
        }
        Command::SelectTimeout(to, duration_a, duration_b) => {
            // Select from two waited messages, futures complete at
            // the same time when one of them getting failed.
            let reply = match future::select(
                msg::send_bytes_for_reply(to, b"", 0, 0)
                    .expect("send message failed")
                    .up_to(Some(duration_a))
                    .expect("Invalid wait duration."),
                msg::send_bytes_for_reply(to, b"", 0, 0)
                    .expect("send message failed")
                    .up_to(Some(duration_b))
                    .expect("Invalid wait duration."),
            )
            .await
            {
                future::Either::Left((r, _)) | future::Either::Right((r, _)) => r,
            };

            if let Err(e) = reply {
                if e.timed_out() {
                    let _ = msg::send(to, b"timeout", 0).expect("send message failed");
                } else {
                    panic!("timeout has not been triggered.")
                }
            }
        }
    }
}
