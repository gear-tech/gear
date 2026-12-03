// Copyright (C) Gear Technologies Inc.
// SPDX-License-Identifier: GPL-3.0-or-later WITH Classpath-exception-2.0

//! Runtime-specific benchmarks, not an on-chain pallet or a replacement weight schedule.
//!
//! FRAME times only the `}: { ... }` block: deterministic key generation/signing,
//! fixture writes and expected-root computation precede it; assertions follow it.
//! Storage-root recalculation is reported separately by the CLI. Keep verification
//! enabled. Release calibration uses Wasm, --steps 50 --repeat 20
//! on reference hardware, not wall-clock assertions in unit tests.
//! Session on_initialize already reserves max_block; do not add these measurements
//! to that reservation. Upstream base weights and conservative allowances stay intact.

extern crate alloc;

use crate::{
    AccountId, Beefy, GearEthBridge, Runtime, RuntimeOrigin, Session, SessionKeys, Staking, System,
    beefy_activation::placeholder_beefy_key,
    pallet_session_historical,
    session_history::{self, ActiveSessionKeys, LegacySessionRoots},
};
use frame_benchmarking::benchmarks;
use frame_support::{
    assert_ok,
    traits::{Currency, Get, KeyOwnerProofSystem, OnInitialize, OneSessionHandler},
};
use parity_scale_codec::Encode;
use sp_core::{H160, H256};
use sp_runtime::traits::OpaqueKeys;
use sp_std::{marker::PhantomData, prelude::*};

// Like frame_system_benchmarking::Pallet: a benchmark adapter only. No call index,
// runtime metadata, genesis configuration, or production storage is introduced.
pub struct Pallet<T>(PhantomData<T>);
pub trait Config: frame_system::Config {}
impl Config for Runtime {}

fn account(index: u32) -> AccountId {
    frame_benchmarking::account("beefy-validator", index, 0)
}

fn placeholder_keys(owner: &AccountId, index: u32) -> SessionKeys {
    let bytes = sp_io::hashing::blake2_256(&(b"beefy-benchmark", index).encode());
    SessionKeys {
        babe: sp_core::sr25519::Public::from_raw(bytes).into(),
        grandpa: sp_core::ed25519::Public::from_raw(bytes).into(),
        im_online: sp_core::sr25519::Public::from_raw(bytes).into(),
        authority_discovery: sp_core::sr25519::Public::from_raw(bytes).into(),
        beefy: placeholder_beefy_key(owner),
    }
}

fn keys(owner: &AccountId, index: u32) -> (SessionKeys, Vec<u8>) {
    // Raw seeds avoid repeated mnemonic derivation outside the timed benchmark.
    let seed = H256::from(sp_io::hashing::blake2_256(
        &(b"BeefyBenchmark", index).encode(),
    ));
    let generated = SessionKeys::generate(
        &owner.encode(),
        Some(alloc::format!("{seed:#x}").into_bytes()),
    );
    (generated.keys, generated.proof.encode())
}

fn reset_registry() {
    for owner in pallet_session::NextKeys::<Runtime>::iter_keys().collect::<Vec<_>>() {
        pallet_session::NextKeys::<Runtime>::remove(owner);
    }
    for key in pallet_session::KeyOwner::<Runtime>::iter_keys().collect::<Vec<_>>() {
        pallet_session::KeyOwner::<Runtime>::remove(key);
    }
    System::set_block_number(10);
    frame_system::BlockHash::<Runtime>::insert(0, H256::repeat_byte(9));
}

fn seed_registration(owner: &AccountId, keys: &SessionKeys) {
    pallet_session::NextKeys::<Runtime>::insert(owner, keys);
    for kind in SessionKeys::key_ids() {
        pallet_session::KeyOwner::<Runtime>::insert((*kind, keys.get_raw(*kind).to_vec()), owner);
    }
}

fn registration_fixture() -> (AccountId, AccountId, SessionKeys, Vec<u8>) {
    reset_registry();
    let owner = account(0);
    let controller: AccountId = frame_benchmarking::account("beefy-controller", 0, 0);
    // Exercise caller/controller -> validator/stash conversion, not a bypass hook.
    pallet_staking::Bonded::<Runtime>::insert(&owner, &controller);
    pallet_staking::Ledger::<Runtime>::insert(
        &controller,
        pallet_staking::StakingLedger::<Runtime>::new(owner.clone(), 1),
    );
    frame_system::Account::<Runtime>::mutate(&controller, |info| {
        info.providers = 1;
        info.consumers = 1;
    });
    let (keys, proof) = keys(&controller, 0);
    (owner, controller, keys, proof)
}

fn assert_registered(owner: &AccountId, keys: &SessionKeys) {
    assert_eq!(
        pallet_session::NextKeys::<Runtime>::get(owner),
        Some(keys.clone())
    );
    for kind in SessionKeys::key_ids() {
        assert_eq!(
            Session::key_owner(*kind, keys.get_raw(*kind)),
            Some(owner.clone())
        );
    }
}

fn assert_purged(owner: &AccountId, keys: &SessionKeys) {
    assert!(!pallet_session::NextKeys::<Runtime>::contains_key(owner));
    for kind in SessionKeys::key_ids() {
        assert!(Session::key_owner(*kind, keys.get_raw(*kind)).is_none());
    }
}

fn exposure_fixture(entries: &[(AccountId, SessionKeys)], nominators: u32) {
    pallet_staking::ActiveEra::<Runtime>::put(pallet_staking::ActiveEraInfo {
        index: 0,
        start: None,
    });
    pallet_staking::CurrentEra::<Runtime>::put(0);
    for (owner, _) in entries {
        pallet_staking::EraInfo::<Runtime>::set_exposure(
            0,
            owner,
            pallet_staking::Exposure {
                total: nominators as u128 + 1,
                own: 1,
                others: (0..nominators)
                    .map(|i| pallet_staking::IndividualExposure {
                        who: frame_benchmarking::account("beefy-nominator", i, 0),
                        value: 1,
                    })
                    .collect(),
            },
        );
    }
}

fn history_fixture(n: u32, e: u32) -> Vec<(AccountId, SessionKeys)> {
    let entries = (0..n)
        .map(|i| {
            let owner = account(i);
            let keys = keys(&owner, i).0;
            (owner, keys)
        })
        .collect::<Vec<_>>();
    exposure_fixture(&entries, e);
    pallet_session::CurrentIndex::<Runtime>::put(17);
    pallet_session::QueuedKeys::<Runtime>::put(&entries);
    entries
}

fn consensus_fixture(current_count: u32, next_count: u32) -> Vec<(AccountId, SessionKeys)> {
    reset_registry();
    pallet_beefy::GenesisBlock::<Runtime>::kill();
    let current = (0..current_count)
        .map(|i| {
            let owner = account(i);
            let keys = keys(&owner, i).0;
            (owner, keys)
        })
        .collect::<Vec<_>>();
    let next = (current_count..current_count + next_count)
        .map(|i| {
            let owner = account(i);
            let keys = keys(&owner, i).0;
            (owner, keys)
        })
        .collect::<Vec<_>>();
    ActiveSessionKeys::put(&current);
    pallet_session::QueuedKeys::<Runtime>::put(&next);
    pallet_session::CurrentIndex::<Runtime>::put(1);
    pallet_staking::ValidatorCount::<Runtime>::put(current_count.max(next_count));
    fn authorities(
        entries: &[(AccountId, SessionKeys)],
    ) -> impl Iterator<Item = (&AccountId, crate::BeefyId)> {
        entries
            .iter()
            .map(|(owner, keys)| (owner, keys.beefy.clone()))
    }
    <Beefy as OneSessionHandler<AccountId>>::on_new_session(
        true,
        authorities(&current),
        authorities(&next),
    );
    crate::Mmr::on_initialize(System::block_number());
    assert!(crate::beefy_activation::ready(
        crate::MaxActiveValidators::get()
    ));
    current
}

fn bridge_fixture(current: u32, next: u32, bound: bool) {
    let entries = consensus_fixture(current, next);
    pallet_gear_eth_bridge::DestinationBinding::<Runtime>::kill();
    pallet_gear_eth_bridge::BridgeDomain::<Runtime>::kill();
    let authorities = entries
        .iter()
        .map(|(owner, keys)| (owner, keys.grandpa.clone()));
    <GearEthBridge as OneSessionHandler<AccountId>>::on_new_session(
        true,
        authorities.clone(),
        authorities,
    );
    // A handover's pending clear has completed before the measured admission.
    GearEthBridge::on_initialize(11);
    GearEthBridge::on_initialize(12);
    assert_ok!(GearEthBridge::pause(RuntimeOrigin::root()));
    if bound {
        pallet_beefy::GenesisBlock::<Runtime>::put(Some(9));
        assert_ok!(GearEthBridge::bind_destination(
            RuntimeOrigin::root(),
            H256::repeat_byte(1),
            H160::repeat_byte(3)
        ));
    }
}

fn send_fixture() -> (AccountId, Vec<u8>) {
    let sender = frame_benchmarking::account("bridge-sender", 0, 0);
    let fee = <crate::Balances as Currency<AccountId>>::minimum_balance();
    let _ = <crate::Balances as Currency<AccountId>>::make_free_balance_be(
        &sender,
        fee.saturating_mul(2),
    );
    assert_ok!(GearEthBridge::set_fee(RuntimeOrigin::root(), fee));
    let capacity: u32 = <Runtime as pallet_gear_eth_bridge::Config>::QueueCapacity::get();
    frame_support::storage::unhashed::put(
        &frame_support::storage::storage_prefix(b"GearEthBridge", b"Queue"),
        &vec![H256::repeat_byte(7); capacity.saturating_sub(1) as usize],
    );
    (
        sender,
        vec![
            42;
            <<Runtime as pallet_gear_eth_bridge::Config>::MaxPayloadSize as Get<u32>>::get()
                as usize
        ],
    )
}

fn assert_sent() {
    let queue: Vec<H256> = frame_support::storage::unhashed::get(
        &frame_support::storage::storage_prefix(b"GearEthBridge", b"Queue"),
    )
    .expect("accepted queue persists");
    assert_eq!(
        queue.len(),
        <<Runtime as pallet_gear_eth_bridge::Config>::QueueCapacity as Get<u32>>::get() as usize
    );
}

benchmarks! {
    register_keys {
        let (owner, controller, keys, proof) = registration_fixture();
        let submitted = keys.clone();
    }: {
        Session::set_keys(RuntimeOrigin::signed(controller), submitted, proof)?;
    } verify {
        assert_registered(&owner, &keys);
    }

    rotate_legacy_keys {
        let (owner, controller, keys, proof) = registration_fixture();
        let submitted = keys.clone();
        let previous = placeholder_keys(&owner, 1);
        seed_registration(&owner, &previous);
    }: {
        Session::set_keys(RuntimeOrigin::signed(controller), submitted, proof)?;
    } verify {
        assert_registered(&owner, &keys);
        for kind in SessionKeys::key_ids() {
            assert!(Session::key_owner(*kind, previous.get_raw(*kind)).is_none());
        }
    }

    rotate_keys {
        let (owner, controller, keys, proof) = registration_fixture();
        let submitted = keys.clone();
        let (previous, previous_proof) = self::keys(&controller, 1);
        assert_ok!(Session::set_keys(RuntimeOrigin::signed(controller.clone()), previous.clone(), previous_proof));
    }: {
        Session::set_keys(RuntimeOrigin::signed(controller), submitted, proof)?;
    } verify {
        assert_registered(&owner, &keys);
        for kind in SessionKeys::key_ids() {
            assert!(Session::key_owner(*kind, previous.get_raw(*kind)).is_none());
        }
    }

    reject_registration {
        let (owner, controller, keys, mut proof) = registration_fixture();
        // Keep the five-signature encoding intact, but invalidate the final signature.
        *proof.last_mut().expect("native proof is nonempty") ^= 1;
        let result;
    }: {
        result = Session::set_keys(RuntimeOrigin::signed(controller), keys, proof);
    } verify {
        assert_eq!(result, Err(pallet_session::Error::<Runtime>::InvalidProof.into()));
        assert!(!pallet_session::NextKeys::<Runtime>::contains_key(&owner));
    }

    purge_keys {
        let (owner, controller, keys, proof) = registration_fixture();
        assert_ok!(Session::set_keys(RuntimeOrigin::signed(controller.clone()), keys.clone(), proof));
    }: {
        Session::purge_keys(RuntimeOrigin::signed(controller))?;
    } verify {
        assert_purged(&owner, &keys);
    }

    purge_legacy_keys {
        let (owner, controller, _, _) = registration_fixture();
        let keys = placeholder_keys(&owner, 1);
        seed_registration(&owner, &keys);
    }: {
        Session::purge_keys(RuntimeOrigin::signed(controller))?;
    } verify {
        assert_purged(&owner, &keys);
    }

    activate {
        let n in 1 .. 1000;
        let q in 1 .. 1000;
        consensus_fixture(n, q);
    }: {
        Beefy::set_new_genesis(RuntimeOrigin::root(), 1)?;
    } verify {
        assert_eq!(pallet_beefy::GenesisBlock::<Runtime>::get(), Some(11));
        assert_eq!(pallet_beefy::Authorities::<Runtime>::get().len(), n as usize);
        assert_eq!(pallet_beefy::NextAuthorities::<Runtime>::get().len(), q as usize);
    }

    bridge_unpause_bound {
        let n in 1 .. 256;
        let q in 1 .. 256;
        bridge_fixture(n, q, true);
    }: {
        GearEthBridge::unpause(RuntimeOrigin::root())?;
    } verify {
        assert!(crate::bridge_leaf::BridgeReadiness::get());
        assert_eq!(frame_support::storage::unhashed::get::<bool>(
            &frame_support::storage::storage_prefix(b"GearEthBridge", b"Paused")), Some(false));
    }

    bridge_send_bound {
        let n in 1 .. 256;
        let q in 1 .. 256;
        bridge_fixture(n, q, true);
        assert_ok!(GearEthBridge::unpause(RuntimeOrigin::root()));
        let (sender, payload) = send_fixture();
    }: {
        GearEthBridge::send_eth_message(RuntimeOrigin::signed(sender), H160::repeat_byte(4), payload)?;
    } verify {
        assert_sent();
    }

    bridge_send_legacy {
        bridge_fixture(1, 1, false);
        assert_ok!(GearEthBridge::unpause(RuntimeOrigin::root()));
        let (sender, payload) = send_fixture();
    }: {
        GearEthBridge::send_eth_message(RuntimeOrigin::signed(sender), H160::repeat_byte(4), payload)?;
    } verify {
        assert_sent();
    }

    bridge_reject_capacity {
        let n in 257 .. 1000;
        let s in 0 .. 3;
        let current = if s == 0 || s == 2 { n } else { 2 };
        let next = if s == 1 || s == 2 { n } else { 2 };
        bridge_fixture(current, next, true);
        if s == 3 { pallet_staking::ValidatorCount::<Runtime>::put(n); }
        // Reachable after an enabled lane's actual or desired committee grows.
        frame_support::storage::unhashed::put(&frame_support::storage::storage_prefix(b"GearEthBridge", b"Paused"), &false);
        let (sender, payload) = send_fixture();
        let balance = crate::Balances::free_balance(&sender);
        let result;
    }: {
        result = GearEthBridge::send_eth_message(RuntimeOrigin::signed(sender.clone()), H160::repeat_byte(4), payload);
    } verify {
        assert_eq!(result.unwrap_err().error, pallet_gear_eth_bridge::Error::<Runtime>::BridgeNotReady.into());
        assert_eq!(crate::Balances::free_balance(&sender), balance);
        let queue: Vec<H256> = frame_support::storage::unhashed::get(
            &frame_support::storage::storage_prefix(b"GearEthBridge", b"Queue"),
        ).unwrap();
        assert_eq!(queue.len(), <<Runtime as pallet_gear_eth_bridge::Config>::QueueCapacity as Get<u32>>::get() as usize - 1);
    }

    historical_root {
        let n in 1 .. 256;
        // More than one 256-nominator page; no claim this bounds full exposure.
        let e in 0 .. 1024;
        let entries = history_fixture(n, e);
        let expected = session_history::root(&entries, Some(0));
        let actual;
    }: {
        actual = session_history::root(&entries, Some(0));
    } verify {
        assert_eq!(actual, expected);
        assert_eq!(actual.1, n);
        assert_eq!(Staking::eras_stakers(0, &entries[0].0).others.len(), e as usize);
    }

    session_start {
        let n in 1 .. 256;
        let e in 0 .. 1024;
        let entries = history_fixture(n, e);
        let expected = session_history::root(&entries, Some(0));
        pallet_session_historical::StoredRange::<Runtime>::put((16, 18));
        // The two migration-boundary roots are pruned only with their sessions.
        LegacySessionRoots::insert(15, expected);
        LegacySessionRoots::insert(16, expected);
        pallet_session_historical::HistoricalSessions::<Runtime>::insert(16, expected);
    }: {
        <session_history::SessionManager as pallet_session::SessionManager<AccountId>>::start_session(17);
    } verify {
        assert_eq!(ActiveSessionKeys::get(), entries);
        assert_eq!(pallet_session_historical::HistoricalSessions::<Runtime>::get(17), Some(expected));
        assert_eq!(pallet_session_historical::StoredRange::<Runtime>::get(), Some((16, 18)));
        assert!(!LegacySessionRoots::contains_key(15));
        assert!(LegacySessionRoots::contains_key(16));
        let key = entries[0].1.beefy.clone();
        let proof = session_history::SessionKeyOwnerProof::prove((sp_consensus_beefy::KEY_TYPE, key.clone())).expect("committed owner");
        assert_eq!(session_history::SessionKeyOwnerProof::check_proof((sp_consensus_beefy::KEY_TYPE, key), proof), Some((entries[0].0.clone(), Staking::eras_stakers(0, &entries[0].0))));
    }

    impl_benchmark_test_suite!(Pallet, test_externalities(), Runtime);
}

#[cfg(test)]
fn test_externalities() -> sp_io::TestExternalities {
    let mut ext = sp_io::TestExternalities::default();
    ext.register_extension(sp_keystore::KeystoreExt::new(
        sp_keystore::testing::MemoryKeystore::new(),
    ));
    ext
}
