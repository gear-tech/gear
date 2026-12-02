// Copyright (C) Gear Technologies Inc.
// SPDX-License-Identifier: GPL-3.0-or-later WITH Classpath-exception-2.0

use super::*;
use crate::governance::pallet_custom_origins::Origin as CustomOrigin;
use frame_support::traits::{
    OriginTrait, StorePreimage,
    schedule::{DispatchTime, v3::Anon},
};
use pallet_bounties::{BountyApprovals, BountyStatus, Call as BountyCall};
use pallet_treasury::{
    Call as TreasuryCall, Error as TreasuryError, Event as TreasuryEvent, OutstandingCommitments,
    SettlementReserve, Spends,
};
use pallet_utility::{Call as UtilityCall, Event as UtilityEvent};
use sp_runtime::{DispatchError, DispatchResult, MultiAddress, traits::Hash as _};

const AMOUNT: Balance = 10 * UNITS;

fn ext() -> sp_io::TestExternalities {
    ExtBuilder::default()
        .initial_authorities(vec![bridge_test_authority(
            AccountKeyring::Charlie,
            "Charlie",
        )])
        .stash(STASH)
        .endowed_accounts(vec![AccountKeyring::Alice.to_account_id()])
        .endowment(ENDOWMENT)
        .build()
}

fn signed() -> RuntimeOrigin {
    RuntimeOrigin::signed(AccountKeyring::Alice.to_account_id())
}

fn spender() -> RuntimeOrigin {
    CustomOrigin::SmallTipper.into()
}

fn beneficiary() -> AccountId {
    AccountKeyring::Bob.to_account_id()
}

fn dispatch(call: RuntimeCall, origin: RuntimeOrigin) -> DispatchResult {
    call.dispatch(origin).map(|_| ()).map_err(|err| err.error)
}

fn propose_bounty() {
    assert_ok!(dispatch(
        RuntimeCall::Bounties(BountyCall::propose_bounty {
            value: BountyValueMinimum::get(),
            description: vec![],
        }),
        signed(),
    ));
}

fn filtered_calls(bounty_id: u32) -> [RuntimeCall; 3] {
    [
        RuntimeCall::Treasury(TreasuryCall::spend_local {
            amount: AMOUNT,
            beneficiary: MultiAddress::Id(beneficiary()),
        }),
        RuntimeCall::Bounties(BountyCall::approve_bounty { bounty_id }),
        spend(AMOUNT, Some(3)),
    ]
}

fn spend(amount: Balance, valid_from: Option<BlockNumber>) -> RuntimeCall {
    RuntimeCall::Treasury(TreasuryCall::spend {
        asset_kind: Box::new(()),
        amount,
        beneficiary: Box::new(beneficiary()),
        valid_from,
    })
}

fn batch(calls: Vec<RuntimeCall>) -> RuntimeCall {
    RuntimeCall::Utility(UtilityCall::batch { calls })
}

fn assert_legacy_unchanged() {
    assert_eq!(Treasury::proposal_count(), 0);
    assert!(Treasury::approvals().is_empty());
    assert!(Treasury::proposals(0).is_none());
    assert!(BountyApprovals::<Runtime>::get().is_empty());
    assert_eq!(
        pallet_bounties::Bounties::<Runtime>::get(0)
            .unwrap()
            .get_status(),
        BountyStatus::Proposed,
    );
}

fn fund_treasury(amount: Balance) {
    assert_ok!(Balances::transfer_keep_alive(
        signed(),
        MultiAddress::Id(Treasury::account_id()),
        amount,
    ));
}

fn activate_with_surplus(surplus: Balance) {
    fund_treasury(3 * AMOUNT);
    let reserve = Balances::free_balance(Treasury::account_id()) - EXISTENTIAL_DEPOSIT - surplus;
    assert_ok!(Treasury::activate_settlement_policy(
        RuntimeOrigin::root(),
        reserve
    ));
}

#[test]
fn utility_preserves_commitments_only_for_successful_inner_spends() {
    ext().execute_with(|| {
        activate_with_surplus(10 * UNITS);
        let error = TreasuryError::<Runtime>::InsufficientLiquidity.into();
        let calls = || vec![spend(7 * UNITS, None), spend(5 * UNITS, None)];
        let committed = || pallet_treasury::OutstandingCommitments::<Runtime>::get();

        assert_ok!(dispatch(
            batch(vec![RuntimeCall::Utility(UtilityCall::batch_all {
                calls: calls()
            })]),
            spender(),
        ));
        System::assert_last_event(RuntimeEvent::Utility(UtilityEvent::BatchInterrupted {
            index: 0,
            error,
        }));
        assert_eq!(committed(), Some(0));
        assert!(!Spends::<Runtime>::contains_key(0));

        assert_ok!(dispatch(batch(calls()), spender()));
        System::assert_last_event(RuntimeEvent::Utility(UtilityEvent::BatchInterrupted {
            index: 1,
            error,
        }));
        assert_eq!(committed(), Some(7 * UNITS));

        assert_ok!(dispatch(
            RuntimeCall::Utility(UtilityCall::force_batch {
                calls: vec![spend(5 * UNITS, None), spend(3 * UNITS, None)],
            }),
            spender(),
        ));
        System::assert_has_event(RuntimeEvent::Utility(UtilityEvent::ItemFailed { error }));
        assert_eq!(committed(), Some(10 * UNITS));
        assert_eq!(Spends::<Runtime>::iter_keys().count(), 2);
    });
}

#[test]
fn approvals_scheduled_in_pilot_compete_for_liquidity_at_enactment() {
    ext().execute_with(|| {
        let tasks = [AMOUNT; 2].map(|amount| {
            <Scheduler as Anon<BlockNumber, RuntimeCall, OriginCaller>>::schedule(
                DispatchTime::At(2),
                None,
                0,
                spender().into_caller(),
                Preimage::bound(spend(amount, None)).unwrap(),
            )
            .unwrap()
        });
        activate_with_surplus(AMOUNT);
        System::set_block_number(2);
        Scheduler::on_initialize(2);
        let results = [
            Ok(()),
            Err(TreasuryError::<Runtime>::InsufficientLiquidity.into()),
        ];
        for (task, result) in tasks.into_iter().zip(results) {
            System::assert_has_event(RuntimeEvent::Scheduler(
                pallet_scheduler::Event::Dispatched {
                    task,
                    id: None,
                    result,
                },
            ));
        }
        assert_eq!(
            pallet_treasury::OutstandingCommitments::<Runtime>::get(),
            Some(AMOUNT)
        );
        assert_eq!(Spends::<Runtime>::iter_keys().count(), 1);
    });
}

#[test]
fn restricted_calls_are_filtered_directly_and_through_nested_utility() {
    ext().execute_with(|| {
        propose_bounty();
        let filtered: DispatchError = frame_system::Error::<Runtime>::CallFiltered.into();
        for (index, call) in filtered_calls(0).into_iter().enumerate() {
            assert_noop!(dispatch(call.clone(), spender()), filtered);
            let calls = || vec![spend(AMOUNT, None), call.clone(), spend(AMOUNT, None)];

            assert_ok!(dispatch(
                batch(vec![RuntimeCall::Utility(UtilityCall::batch_all {
                    calls: calls(),
                })]),
                spender(),
            ));
            System::assert_last_event(RuntimeEvent::Utility(UtilityEvent::BatchInterrupted {
                index: 0,
                error: filtered,
            }));
            assert_eq!(Spends::<Runtime>::iter_keys().count(), index);

            System::reset_events();
            assert_ok!(dispatch(batch(vec![batch(calls())]), spender()));
            System::assert_has_event(RuntimeEvent::Utility(UtilityEvent::BatchInterrupted {
                index: 1,
                error: filtered,
            }));
            assert_eq!(Spends::<Runtime>::iter_keys().count(), index + 1);
        }

        System::reset_events();
        let [local, bounty, deferred] = filtered_calls(0);
        assert_ok!(dispatch(
            batch(vec![RuntimeCall::Utility(UtilityCall::force_batch {
                calls: vec![
                    spend(AMOUNT, None),
                    local,
                    bounty,
                    deferred,
                    spend(AMOUNT, None),
                ],
            })]),
            spender(),
        ));
        let failures = System::events()
            .into_iter()
            .filter_map(|record| match record.event {
                RuntimeEvent::Utility(UtilityEvent::ItemFailed { error }) => Some(error),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(failures, [filtered; 3]);
        System::assert_has_event(RuntimeEvent::Utility(
            UtilityEvent::BatchCompletedWithErrors,
        ));
        assert_eq!(Spends::<Runtime>::iter_keys().count(), 5);
        assert_legacy_unchanged();
    });
}

#[test]
fn restricted_calls_are_filtered_through_proxy_and_scheduler() {
    ext().execute_with(|| {
        propose_bounty();
        let filtered = frame_system::Error::<Runtime>::CallFiltered.into();
        assert_ok!(Proxy::add_proxy(
            signed(),
            MultiAddress::Id(beneficiary()),
            ProxyType::Any,
            0,
        ));
        let calls = filtered_calls(0);
        for call in &calls {
            assert_ok!(dispatch(
                RuntimeCall::Proxy(pallet_proxy::Call::proxy {
                    real: MultiAddress::Id(AccountKeyring::Alice.to_account_id()),
                    force_proxy_type: Some(ProxyType::Any),
                    call: Box::new(call.clone()),
                }),
                RuntimeOrigin::signed(beneficiary()),
            ));
            System::assert_last_event(RuntimeEvent::Proxy(pallet_proxy::Event::ProxyExecuted {
                result: Err(filtered),
            }));
        }

        let [local, bounty, deferred] = calls;
        let real = AccountKeyring::Alice.to_account_id();
        let deposit = AnnouncementDepositBase::get() + AnnouncementDepositFactor::get();
        assert_ok!(Balances::transfer_keep_alive(
            signed(),
            beneficiary().into(),
            EXISTENTIAL_DEPOSIT + deposit,
        ));
        assert_ok!(Proxy::announce(
            RuntimeOrigin::signed(beneficiary()),
            real.clone().into(),
            BlakeTwo256::hash_of(&deferred),
        ));
        assert_ok!(Proxy::proxy_announced(
            signed(),
            beneficiary().into(),
            real.into(),
            Some(ProxyType::Any),
            Box::new(deferred.clone()),
        ));
        System::assert_last_event(RuntimeEvent::Proxy(pallet_proxy::Event::ProxyExecuted {
            result: Err(filtered),
        }));

        let tasks = [local, bounty, deferred, spend(AMOUNT, None)].map(|call| {
            <Scheduler as Anon<BlockNumber, RuntimeCall, OriginCaller>>::schedule(
                DispatchTime::At(2),
                None,
                0,
                spender().into_caller(),
                Preimage::bound(call).unwrap(),
            )
            .unwrap()
        });
        System::set_block_number(2);
        Scheduler::on_initialize(2);
        let expected = [Err(filtered), Err(filtered), Err(filtered), Ok(())];
        for (task, result) in tasks.into_iter().zip(expected) {
            System::assert_has_event(RuntimeEvent::Scheduler(
                pallet_scheduler::Event::Dispatched {
                    task,
                    id: None,
                    result,
                },
            ));
        }
        assert!(Spends::<Runtime>::contains_key(0));
        assert_legacy_unchanged();
    });
}

#[test]
fn root_and_whitelist_enact_legacy_calls_and_existing_approvals_are_funded() {
    ext().execute_with(|| {
        for _ in 0..3 {
            propose_bounty();
        }
        // Seed old approvals through the pallet methods and prove the custom origin satisfies them.
        assert_ok!(Treasury::spend_local(
            spender(),
            AMOUNT,
            MultiAddress::Id(beneficiary()),
        ));
        assert_ok!(Bounties::approve_bounty(spender(), 0));

        for call in filtered_calls(1) {
            assert_ok!(dispatch(call, RuntimeOrigin::root()));
        }
        for call in filtered_calls(2) {
            let call_hash = BlakeTwo256::hash_of(&call);
            assert_ok!(dispatch(
                RuntimeCall::Whitelist(pallet_whitelist::Call::whitelist_call { call_hash }),
                RuntimeOrigin::root(),
            ));
            let enact = RuntimeCall::Whitelist(
                pallet_whitelist::Call::dispatch_whitelisted_call_with_preimage {
                    call: Box::new(call),
                },
            );
            assert_noop!(dispatch(enact.clone(), signed()), DispatchError::BadOrigin);
            let origin = CustomOrigin::WhitelistedCaller;
            assert_ok!(dispatch(enact.clone(), origin.clone().into()));
            assert!(matches!(
                System::events().last().unwrap().event,
                RuntimeEvent::Whitelist(pallet_whitelist::Event::WhitelistedCallDispatched {
                    call_hash: enacted,
                    result: Ok(_),
                }) if enacted == call_hash
            ));
            assert_noop!(
                dispatch(enact, origin.into()),
                pallet_whitelist::Error::<Runtime>::CallIsNotWhitelisted,
            );
        }

        assert_ok!(Treasury::spend_local(
            spender(),
            AMOUNT,
            MultiAddress::Id(beneficiary()),
        ));
        assert_ok!(dispatch(
            RuntimeCall::Treasury(TreasuryCall::remove_approval { proposal_id: 3 }),
            CustomOrigin::Treasurer.into(),
        ));
        assert_eq!(Treasury::approvals().as_slice(), &[0, 1, 2]);
        assert_eq!(BountyApprovals::<Runtime>::get().as_slice(), &[0, 1, 2]);
        assert!(Balances::reserved_balance(AccountKeyring::Alice.to_account_id()) > 0);
        let bounty_value = BountyValueMinimum::get();
        fund_treasury(3 * (AMOUNT + bounty_value));
        assert!(!pallet_staking::Bonded::<Runtime>::contains_key(
            Treasury::account_id()
        ));
        assert!(
            !pallet_nomination_pools::PoolMembers::<Runtime>::contains_key(Treasury::account_id())
        );
        let period = SpendPeriod::get();
        System::set_block_number(period);
        Treasury::on_initialize(period);

        assert_eq!(Treasury::pot(), 0);
        assert_eq!(
            Balances::free_balance(Treasury::account_id()),
            EXISTENTIAL_DEPOSIT
        );
        assert!(Treasury::approvals().is_empty());
        assert_eq!(Balances::free_balance(beneficiary()), 3 * AMOUNT);
        assert_eq!(
            Balances::reserved_balance(AccountKeyring::Alice.to_account_id()),
            0
        );
        assert!(BountyApprovals::<Runtime>::get().is_empty());
        for index in 0..3 {
            assert!(Treasury::proposals(index).is_none());
            assert_eq!(
                pallet_bounties::Bounties::<Runtime>::get(index)
                    .unwrap()
                    .get_status(),
                BountyStatus::Funded,
            );
            assert_eq!(
                Balances::free_balance(Bounties::bounty_account_id(index)),
                bounty_value
            );
        }
        assert_ok!(dispatch(
            RuntimeCall::Bounties(BountyCall::close_bounty { bounty_id: 0 }),
            CustomOrigin::Treasurer.into(),
        ));
        assert!(!pallet_bounties::Bounties::<Runtime>::contains_key(0));
        assert_eq!(Treasury::pot(), bounty_value);
    });
}

#[test]
fn staking_lock_limits_legacy_treasury_settlement_to_spendable_funds() {
    ext().execute_with(|| {
        let treasury = Treasury::account_id();
        let beneficiary = beneficiary();
        let proposer = AccountKeyring::Alice.to_account_id();
        let bounty_account = Bounties::bounty_account_id(0);
        let bounty_value = BountyValueMinimum::get();
        let local_amount = bounty_value + 1;
        let locked = local_amount + EXISTENTIAL_DEPOSIT;
        let spend_at = |period_number| {
            let block = SpendPeriod::get() * period_number;
            System::set_block_number(block);
            Treasury::on_initialize(block);
        };

        fund_treasury(local_amount);
        assert_ok!(Staking::bond(
            RuntimeOrigin::signed(treasury.clone()),
            locked,
            pallet_staking::RewardDestination::Staked,
        ));
        assert_ok!(Treasury::spend_local(
            spender(),
            local_amount,
            MultiAddress::Id(beneficiary.clone()),
        ));
        propose_bounty();
        assert_ok!(Bounties::approve_bounty(spender(), 0));
        let issuance = Balances::total_issuance();

        spend_at(1);
        assert_eq!(Treasury::approvals().as_slice(), &[0]);
        assert!(Treasury::proposals(0).is_some());
        assert_eq!(BountyApprovals::<Runtime>::get().as_slice(), &[0]);
        assert_eq!(
            pallet_bounties::Bounties::<Runtime>::get(0)
                .unwrap()
                .get_status(),
            BountyStatus::Approved,
        );
        assert_eq!(
            Balances::reserved_balance(&proposer),
            BountyDepositBase::get()
        );
        assert_eq!(Balances::free_balance(&beneficiary), 0);
        assert_eq!(Balances::free_balance(&bounty_account), 0);
        assert_eq!(Balances::free_balance(&treasury), locked);
        assert_eq!(Balances::total_issuance(), issuance);

        // The bounty fits exactly; the local proposal is one base unit short.
        fund_treasury(bounty_value);
        spend_at(2);
        assert_eq!(Treasury::approvals().as_slice(), &[0]);
        assert!(Treasury::proposals(0).is_some());
        assert!(BountyApprovals::<Runtime>::get().is_empty());
        assert_eq!(
            pallet_bounties::Bounties::<Runtime>::get(0)
                .unwrap()
                .get_status(),
            BountyStatus::Funded,
        );
        assert_eq!(Balances::reserved_balance(&proposer), 0);
        assert_eq!(Balances::free_balance(&beneficiary), 0);
        assert_eq!(Balances::free_balance(&bounty_account), bounty_value);
        assert_eq!(Balances::free_balance(&treasury), locked);
        assert_eq!(Balances::total_issuance(), issuance);

        fund_treasury(local_amount);
        spend_at(3);
        assert!(Treasury::approvals().is_empty());
        assert!(Treasury::proposals(0).is_none());
        assert_eq!(Balances::free_balance(&beneficiary), local_amount);
        assert_eq!(Balances::free_balance(&bounty_account), bounty_value);
        assert_eq!(Balances::free_balance(&treasury), locked);
        assert_eq!(Balances::total_issuance(), issuance);

        // An affordable later period must not pay either item again.
        fund_treasury(local_amount + bounty_value);
        spend_at(4);
        assert_eq!(Balances::free_balance(&beneficiary), local_amount);
        assert_eq!(Balances::free_balance(&bounty_account), bounty_value);
        assert_eq!(
            Balances::free_balance(&treasury),
            locked + local_amount + bounty_value
        );
        assert_eq!(Balances::total_issuance(), issuance);
    });
}

#[test]
fn unpaid_local_award_stays_queued_while_a_later_award_creates_the_account() {
    ext().execute_with(|| {
        let who = beneficiary();
        fund_treasury(EXISTENTIAL_DEPOSIT + 1);
        for amount in [1, EXISTENTIAL_DEPOSIT] {
            assert_ok!(Treasury::spend_local(spender(), amount, who.clone().into()));
        }

        let period = SpendPeriod::get();
        System::set_block_number(period);
        Treasury::on_initialize(period);
        assert_eq!(Treasury::approvals().as_slice(), &[0]);
        assert!(Treasury::proposals(0).is_some());
        assert_eq!(Balances::free_balance(&who), EXISTENTIAL_DEPOSIT);
        let award = RuntimeEvent::Treasury(TreasuryEvent::Awarded {
            proposal_index: 0,
            award: 1,
            account: who.clone(),
        });
        assert!(!System::events().iter().any(|record| record.event == award));

        System::set_block_number(2 * period);
        Treasury::on_initialize(2 * period);
        System::assert_has_event(award);
        assert!(Treasury::approvals().is_empty());
        assert!(Treasury::proposals(0).is_none());
        assert_eq!(Balances::free_balance(&who), EXISTENTIAL_DEPOSIT + 1);
        assert_eq!(Treasury::pot(), 0);
    });
}

#[test]
fn modern_spends_share_the_origin_cap_with_partial_or_atomic_batch_semantics() {
    ext().execute_with(|| {
        let calls = || {
            vec![
                spend(600 * UNITS, None),
                spend(400 * UNITS, None),
                spend(UNITS, None),
            ]
        };
        assert_noop!(
            dispatch(
                RuntimeCall::Utility(UtilityCall::batch_all { calls: calls() }),
                spender(),
            ),
            TreasuryError::<Runtime>::InsufficientPermission,
        );
        assert_ok!(dispatch(batch(calls()), spender()));
        System::assert_last_event(RuntimeEvent::Utility(UtilityEvent::BatchInterrupted {
            index: 2,
            error: TreasuryError::<Runtime>::InsufficientPermission.into(),
        }));
        assert!(Spends::<Runtime>::contains_key(0));
        assert!(Spends::<Runtime>::contains_key(1));
        assert!(!Spends::<Runtime>::contains_key(2));
        assert_ok!(dispatch(spend(UNITS, None), spender()));
        assert!(Spends::<Runtime>::contains_key(2));

        System::reset_events();
        let scheduled = <Scheduler as Anon<BlockNumber, RuntimeCall, OriginCaller>>::schedule(
            DispatchTime::At(2),
            None,
            0,
            spender().into_caller(),
            Preimage::bound(batch(calls())).unwrap(),
        );
        assert_ok!(scheduled);
        System::set_block_number(2);
        Scheduler::on_initialize(2);
        System::assert_has_event(RuntimeEvent::Utility(UtilityEvent::BatchInterrupted {
            index: 2,
            error: TreasuryError::<Runtime>::InsufficientPermission.into(),
        }));
        assert_eq!(Spends::<Runtime>::iter_keys().count(), 5);
    });
}

#[test]
fn modern_payout_can_retry_after_funding_but_pays_only_once() {
    ext().execute_with(|| {
        let payout = || RuntimeCall::Treasury(TreasuryCall::payout { index: 0 });
        let status = || RuntimeCall::Treasury(TreasuryCall::check_status { index: 0 });
        assert_ok!(dispatch(spend(AMOUNT, None), spender()));
        assert_noop!(
            dispatch(payout(), signed()),
            TreasuryError::<Runtime>::PayoutError
        );
        assert_noop!(
            dispatch(status(), signed()),
            TreasuryError::<Runtime>::NotAttempted
        );
        assert_eq!(Balances::free_balance(beneficiary()), 0);

        fund_treasury(AMOUNT - 1);
        assert_noop!(
            dispatch(payout(), signed()),
            TreasuryError::<Runtime>::PayoutError
        );
        assert_eq!(OutstandingCommitments::<Runtime>::get(), Some(AMOUNT));
        fund_treasury(1);
        assert_ok!(dispatch(payout(), signed()));
        System::assert_last_event(RuntimeEvent::Treasury(TreasuryEvent::Paid {
            index: 0,
            payment_id: (),
        }));
        assert_noop!(
            dispatch(payout(), signed()),
            TreasuryError::<Runtime>::AlreadyAttempted
        );
        assert_noop!(
            dispatch(
                RuntimeCall::Treasury(TreasuryCall::void_spend { index: 0 }),
                CustomOrigin::Treasurer.into(),
            ),
            TreasuryError::<Runtime>::AlreadyAttempted,
        );
        assert_ok!(dispatch(status(), signed()));
        System::assert_last_event(RuntimeEvent::Treasury(TreasuryEvent::SpendProcessed {
            index: 0,
        }));
        assert!(!Spends::<Runtime>::contains_key(0));
        assert_noop!(
            dispatch(payout(), signed()),
            TreasuryError::<Runtime>::InvalidIndex
        );
        assert_eq!(Balances::free_balance(beneficiary()), AMOUNT);
        assert_eq!(Treasury::pot(), 0);
        assert_eq!(
            Balances::free_balance(Treasury::account_id()),
            EXISTENTIAL_DEPOSIT
        );
        assert_eq!(OutstandingCommitments::<Runtime>::get(), Some(0));
    });
}

#[test]
fn treasury_settlement_legacy_payout_preserves_ed_before_new_admission() {
    let mut ext = ext();
    let approve = || dispatch(spend(AMOUNT, None), spender());
    ext.execute_with(|| {
        fund_treasury(AMOUNT - EXISTENTIAL_DEPOSIT);
        assert_ok!(approve());
        // Keep the approved spend and its index, but omit post-upgrade accounting.
        OutstandingCommitments::<Runtime>::kill();
    });
    ext.commit_all().unwrap();

    ext.execute_with(|| {
        let treasury = Treasury::account_id();
        let legacy = Spends::<Runtime>::get(0).expect("pre-upgrade approval");
        System::set_block_number(2);
        Treasury::on_initialize(2);
        assert_eq!(Balances::free_balance(&treasury), AMOUNT);
        assert_noop!(
            Treasury::payout(signed(), 0),
            TreasuryError::<Runtime>::PayoutError
        );
        assert_eq!(Spends::<Runtime>::get(0), Some(legacy));
        assert_eq!(OutstandingCommitments::<Runtime>::get(), None);
        assert_noop!(approve(), TreasuryError::<Runtime>::LegacySpendsOutstanding);

        fund_treasury(EXISTENTIAL_DEPOSIT);
        assert_ok!(Treasury::payout(signed(), 0));
        assert_eq!(Balances::free_balance(&treasury), EXISTENTIAL_DEPOSIT);
        assert_eq!(Balances::free_balance(beneficiary()), AMOUNT);
        assert_ok!(Treasury::check_status(signed(), 0));
        assert!(!Spends::<Runtime>::contains_key(0));
        assert_eq!(OutstandingCommitments::<Runtime>::get(), None);
        assert_noop!(approve(), TreasuryError::<Runtime>::LegacySpendsOutstanding);

        System::set_block_number(3);
        Treasury::on_initialize(3);
        assert_ok!(approve());
        assert!(Spends::<Runtime>::contains_key(1));
        assert_eq!(OutstandingCommitments::<Runtime>::get(), Some(AMOUNT));
    });
}

#[test]
fn modern_spends_keep_their_validity_window_and_can_be_voided() {
    ext().execute_with(|| {
        let payout = |index| RuntimeCall::Treasury(TreasuryCall::payout { index });
        let valid_from = 3;
        assert_ok!(dispatch(
            spend(AMOUNT, Some(valid_from)),
            RuntimeOrigin::root()
        ));
        assert_noop!(
            dispatch(payout(0), signed()),
            TreasuryError::<Runtime>::EarlyPayout
        );
        System::set_block_number(valid_from);
        assert_noop!(
            dispatch(payout(0), signed()),
            TreasuryError::<Runtime>::PayoutError
        );

        let expires = valid_from + PayoutSpendPeriod::get();
        System::set_block_number(expires);
        assert_noop!(
            dispatch(payout(0), signed()),
            TreasuryError::<Runtime>::SpendExpired
        );
        System::set_block_number(expires + 1);
        assert_ok!(dispatch(
            RuntimeCall::Treasury(TreasuryCall::check_status { index: 0 }),
            signed(),
        ));
        System::assert_last_event(RuntimeEvent::Treasury(TreasuryEvent::SpendProcessed {
            index: 0,
        }));
        assert!(!Spends::<Runtime>::contains_key(0));

        assert_ok!(dispatch(spend(AMOUNT, None), spender()));
        let void = RuntimeCall::Treasury(TreasuryCall::void_spend { index: 1 });
        assert_noop!(dispatch(void.clone(), signed()), DispatchError::BadOrigin);
        assert_ok!(dispatch(void, CustomOrigin::Treasurer.into()));
        System::assert_last_event(RuntimeEvent::Treasury(TreasuryEvent::AssetSpendVoided {
            index: 1,
        }));
        assert!(!Spends::<Runtime>::contains_key(1));
        assert_noop!(
            dispatch(payout(1), signed()),
            TreasuryError::<Runtime>::InvalidIndex
        );
    });
}

#[test]
fn treasury_settlement_rejects_pending_legacy_queues() {
    ext().execute_with(|| {
        let root = RuntimeOrigin::root;
        let activate = || Treasury::activate_settlement_policy(root(), AMOUNT);
        fund_treasury(BountyValueMinimum::get() + AMOUNT + CuratorDepositMin::get());
        assert_ok!(Treasury::spend_local(root(), AMOUNT, beneficiary().into()));
        assert_noop!(
            activate(),
            TreasuryError::<Runtime>::LegacySpendsOutstanding
        );
        assert_ok!(Treasury::remove_approval(root(), 0));

        propose_bounty();
        assert_ok!(Bounties::approve_bounty(root(), 0));
        assert_noop!(
            activate(),
            TreasuryError::<Runtime>::LegacySpendsOutstanding
        );
        let period = SpendPeriod::get();
        System::set_block_number(period);
        Treasury::on_initialize(period);
        assert!(BountyApprovals::<Runtime>::get().is_empty());
        let treasury = Treasury::account_id();
        assert_ok!(Bounties::propose_curator(
            root(),
            0,
            treasury.clone().into(),
            1
        ));
        let curator = RuntimeOrigin::signed(treasury);
        assert_ok!(Bounties::accept_curator(curator.clone(), 0));
        assert_noop!(
            activate(),
            TreasuryError::<Runtime>::SettlementPolicyUnavailable
        );
        assert_ok!(Bounties::unassign_curator(curator, 0));

        // The funded bounty and a mere proposal are neither outstanding treasury debits.
        propose_bounty();
        assert_ok!(activate());
    });
}

#[test]
fn treasury_settlement_reserve_is_root_only_and_spends_settle_once() {
    ext().execute_with(|| {
        let root = RuntimeOrigin::root;
        let treasurer = || RuntimeOrigin::from(CustomOrigin::Treasurer);
        fund_treasury(3 * AMOUNT);
        assert_ok!(dispatch(spend(AMOUNT, None), spender()));
        assert_eq!(OutstandingCommitments::<Runtime>::get(), Some(AMOUNT));

        assert_noop!(
            Treasury::activate_settlement_policy(treasurer(), AMOUNT),
            DispatchError::BadOrigin,
        );
        assert_noop!(
            Treasury::activate_settlement_policy(root(), 0),
            TreasuryError::<Runtime>::ZeroReserve,
        );
        assert_noop!(
            Treasury::activate_settlement_policy(root(), 2 * AMOUNT + 1),
            TreasuryError::<Runtime>::InsufficientLiquidity,
        );
        assert_ok!(Treasury::activate_settlement_policy(root(), AMOUNT));
        assert_noop!(
            dispatch(
                RuntimeCall::Treasury(TreasuryCall::increase_reserve { amount: 1 }),
                treasurer(),
            ),
            DispatchError::BadOrigin,
        );
        assert_noop!(
            Treasury::activate_settlement_policy(root(), AMOUNT),
            TreasuryError::<Runtime>::SettlementPolicyAlreadyActive,
        );
        assert_ok!(dispatch(spend(AMOUNT, None), treasurer()));
        assert_noop!(
            dispatch(spend(1, None), treasurer()),
            TreasuryError::<Runtime>::InsufficientLiquidity,
        );
        assert_noop!(
            Treasury::spend_from_reserve(root(), AMOUNT + 1, Box::new(beneficiary()), None),
            TreasuryError::<Runtime>::InsufficientReserve,
        );

        let valid_from = System::block_number() + 1;
        let reserve = RuntimeCall::Treasury(TreasuryCall::spend_from_reserve {
            amount: AMOUNT,
            beneficiary: Box::new(beneficiary()),
            valid_from: Some(valid_from),
        });
        assert_noop!(
            dispatch(reserve.clone(), treasurer()),
            DispatchError::BadOrigin
        );
        let call_hash = BlakeTwo256::hash_of(&reserve);
        assert_ok!(Whitelist::whitelist_call(root(), call_hash));
        assert_ok!(Whitelist::dispatch_whitelisted_call_with_preimage(
            CustomOrigin::WhitelistedCaller.into(),
            Box::new(reserve),
        ));
        System::assert_has_event(RuntimeEvent::Treasury(
            TreasuryEvent::ReserveSpendApproved {
                index: 2,
                amount: AMOUNT,
                remaining_reserve: 0,
            },
        ));
        assert!(Treasury::settlement_enforced());
        assert_eq!(SettlementReserve::<Runtime>::get(), Some(0));
        assert_eq!(OutstandingCommitments::<Runtime>::get(), Some(3 * AMOUNT));
        assert_noop!(
            Treasury::payout(signed(), 2),
            TreasuryError::<Runtime>::EarlyPayout,
        );

        assert_ok!(Treasury::payout(signed(), 0));
        assert_eq!(OutstandingCommitments::<Runtime>::get(), Some(2 * AMOUNT));
        assert_eq!(Balances::free_balance(beneficiary()), AMOUNT);
        assert_noop!(
            Treasury::payout(signed(), 0),
            TreasuryError::<Runtime>::AlreadyAttempted,
        );
        assert_ok!(Treasury::check_status(signed(), 0));
        assert_eq!(OutstandingCommitments::<Runtime>::get(), Some(2 * AMOUNT));
        assert_ok!(Treasury::void_spend(treasurer(), 1));
        assert_eq!(OutstandingCommitments::<Runtime>::get(), Some(AMOUNT));

        let expire_at = valid_from + PayoutSpendPeriod::get();
        System::set_block_number(expire_at);
        assert_noop!(
            Treasury::payout(signed(), 2),
            TreasuryError::<Runtime>::SpendExpired,
        );
        System::set_block_number(expire_at + 1);
        assert_ok!(Treasury::check_status(signed(), 2));
        assert_eq!(OutstandingCommitments::<Runtime>::get(), Some(0));
        assert_eq!(SettlementReserve::<Runtime>::get(), Some(0));
        assert!(Spends::<Runtime>::iter_keys().next().is_none());
    });
}

#[test]
fn treasury_settlement_deficit_and_failed_payment_do_not_release_commitments() {
    ext().execute_with(|| {
        let treasury = Treasury::account_id();
        fund_treasury(2 * AMOUNT + 1);
        assert_ok!(Treasury::activate_settlement_policy(
            RuntimeOrigin::root(),
            AMOUNT
        ));
        assert_ok!(dispatch(spend(AMOUNT, None), spender()));
        assert_ok!(dispatch(spend(1, None), spender()));

        // The first payment fits on its own, but the freeze leaves the reserve uncovered.
        let lock = *b"treas///";
        <Balances as LockableCurrency<_>>::set_lock(
            lock,
            &treasury,
            AMOUNT + EXISTENTIAL_DEPOSIT,
            WithdrawReasons::all(),
        );
        assert_noop!(
            dispatch(spend(1, None), spender()),
            TreasuryError::<Runtime>::InsufficientLiquidity,
        );
        assert_noop!(
            Treasury::spend_from_reserve(RuntimeOrigin::root(), 1, Box::new(beneficiary()), None),
            TreasuryError::<Runtime>::InsufficientLiquidity,
        );
        assert_noop!(
            Treasury::payout(signed(), 0),
            TreasuryError::<Runtime>::InsufficientLiquidity,
        );
        <Balances as LockableCurrency<_>>::remove_lock(lock, &treasury);

        // A transfer below the minimum cannot create the beneficiary. Pay the larger spend first.
        assert_noop!(
            Treasury::payout(signed(), 1),
            TreasuryError::<Runtime>::PayoutError
        );
        assert_eq!(OutstandingCommitments::<Runtime>::get(), Some(AMOUNT + 1));
        assert_ok!(Treasury::payout(signed(), 0));
        assert_ok!(Treasury::payout(signed(), 1));
        assert_eq!(
            Balances::free_balance(&treasury),
            AMOUNT + EXISTENTIAL_DEPOSIT
        );
        assert_eq!(Balances::free_balance(beneficiary()), AMOUNT + 1);
        assert_eq!(SettlementReserve::<Runtime>::get(), Some(AMOUNT));
        assert_eq!(OutstandingCommitments::<Runtime>::get(), Some(0));
    });
}

#[test]
fn treasury_settlement_legacy_awards_only_spend_uncommitted_surplus() {
    ext().execute_with(|| {
        fund_treasury(3 * AMOUNT);
        assert_ok!(Treasury::activate_settlement_policy(
            RuntimeOrigin::root(),
            AMOUNT
        ));
        assert_ok!(dispatch(spend(AMOUNT, None), spender()));
        assert_ok!(Treasury::spend_local(
            RuntimeOrigin::root(),
            AMOUNT + 1,
            beneficiary().into(),
        ));
        let period = SpendPeriod::get();
        System::set_block_number(period);
        Treasury::on_initialize(period);
        assert_eq!(Treasury::approvals().as_slice(), &[0]);
        assert_eq!(Balances::free_balance(beneficiary()), 0);

        fund_treasury(1);
        System::set_block_number(2 * period);
        Treasury::on_initialize(2 * period);
        assert!(Treasury::approvals().is_empty());
        assert_eq!(Balances::free_balance(beneficiary()), AMOUNT + 1);
        assert_eq!(Treasury::pot(), 2 * AMOUNT);
        assert_eq!(OutstandingCommitments::<Runtime>::get(), Some(AMOUNT));
        assert_eq!(SettlementReserve::<Runtime>::get(), Some(AMOUNT));
    });
}

#[test]
fn treasury_settlement_bounties_only_spend_uncommitted_surplus() {
    ext().execute_with(|| {
        let bounty_value = BountyValueMinimum::get();
        let bounty_account = Bounties::bounty_account_id(0);
        let proposer = AccountKeyring::Alice.to_account_id();
        let funded =
            RuntimeEvent::Bounties(pallet_bounties::Event::BountyBecameActive { index: 0 });
        let surplus = bounty_value - 1;
        fund_treasury(2 * AMOUNT + surplus);
        assert_ok!(Treasury::activate_settlement_policy(
            RuntimeOrigin::root(),
            AMOUNT
        ));
        assert_ok!(dispatch(spend(AMOUNT, None), spender()));
        propose_bounty();
        assert_ok!(dispatch(
            RuntimeCall::Bounties(BountyCall::approve_bounty { bounty_id: 0 }),
            RuntimeOrigin::root(),
        ));

        let period = SpendPeriod::get();
        System::set_block_number(period);
        Treasury::on_initialize(period);
        System::assert_has_event(RuntimeEvent::Treasury(TreasuryEvent::Spending {
            budget_remaining: surplus,
        }));
        assert!(!System::events().iter().any(|record| record.event == funded));
        assert_eq!(BountyApprovals::<Runtime>::get().as_slice(), &[0]);
        assert_eq!(
            pallet_bounties::Bounties::<Runtime>::get(0)
                .unwrap()
                .get_status(),
            BountyStatus::Approved,
        );
        assert_eq!(
            Balances::reserved_balance(&proposer),
            BountyDepositBase::get()
        );
        assert_eq!(Balances::free_balance(&bounty_account), 0);
        assert_eq!(Treasury::pot(), 2 * AMOUNT + surplus);
        assert_eq!(OutstandingCommitments::<Runtime>::get(), Some(AMOUNT));
        assert_eq!(SettlementReserve::<Runtime>::get(), Some(AMOUNT));

        fund_treasury(1);
        System::set_block_number(2 * period);
        Treasury::on_initialize(2 * period);
        System::assert_has_event(funded);
        assert!(BountyApprovals::<Runtime>::get().is_empty());
        assert_eq!(
            pallet_bounties::Bounties::<Runtime>::get(0)
                .unwrap()
                .get_status(),
            BountyStatus::Funded,
        );
        assert_eq!(Balances::reserved_balance(&proposer), 0);
        assert_eq!(Balances::free_balance(&bounty_account), bounty_value);
        assert_eq!(Treasury::pot(), 2 * AMOUNT);
        assert_eq!(OutstandingCommitments::<Runtime>::get(), Some(AMOUNT));
        assert_eq!(SettlementReserve::<Runtime>::get(), Some(AMOUNT));
    });
}
