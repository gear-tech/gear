// Copyright (C) Gear Technologies Inc.
// SPDX-License-Identifier: GPL-3.0-or-later WITH Classpath-exception-2.0

#![no_std]

use parity_scale_codec::{Decode, Encode};

#[cfg(feature = "std")]
mod code {
    include!(concat!(env!("OUT_DIR"), "/wasm_binary.rs"));
}

#[cfg(feature = "std")]
pub use code::WASM_BINARY_OPT as WASM_BINARY;

#[derive(Debug, Decode, Encode)]
pub enum Command {
    Unordered,
    Select,
    Join,
    CancelAndContinue,
    FinishWithPendingReply { through_signal: bool },
    CheckRetainedWait,
}

#[cfg(not(feature = "std"))]
mod wasm;
