// This file is part of Substrate.

// Copyright (C) Parity Technologies (UK) Ltd.
// SPDX-License-Identifier: Apache-2.0

// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
// 	http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

//! Treasury pallet benchmarking.

#![cfg(feature = "runtime-benchmarks")]

use super::{Pallet as Treasury, *};

use frame_benchmarking::{
    v1::{account, BenchmarkError},
    v2::*,
};
use frame_support::traits::{EnsureOrigin, OnInitialize};
use frame_system::RawOrigin;
use sp_core::crypto::FromEntropy;

const SEED: u32 = 0;

fn proposal_amount<T: Config<I>, I: 'static>() -> BalanceOf<T, I> {
    T::Currency::minimum_balance().saturating_mul(100u32.into())
}

fn create_approved_proposals<T: Config<I>, I: 'static>(n: u32) -> Result<(), BenchmarkError> {
    let mut approvals = BoundedVec::<ProposalIndex, T::MaxApprovals>::default();
    for index in 0..n {
        // Previously queued proposals can have distinct beneficiaries and nonzero bonds.
        let proposer = account("proposer", index, SEED);
        let beneficiary = account("beneficiary", index, SEED);
        let value = proposal_amount::<T, I>();
        let bond = T::Currency::minimum_balance();
        let _ = T::Currency::make_free_balance_be(&proposer, value);
        T::Currency::reserve(&proposer, bond)?;
        Proposals::<T, I>::insert(
            index,
            Proposal {
                proposer,
                value,
                beneficiary,
                bond,
            },
        );
        approvals
            .try_push(index)
            .map_err(|_| "Too many approvals")?;
    }
    ProposalCount::<T, I>::put(n);
    Approvals::<T, I>::put(approvals);
    Ok(())
}

fn setup_pot_account<T: Config<I>, I: 'static>() {
    let pot_account = Treasury::<T, I>::account_id();
    let value = T::Currency::minimum_balance().saturating_mul(1_000_000_000u32.into());
    let _ = T::Currency::make_free_balance_be(&pot_account, value);
}

fn assert_last_event<T: Config<I>, I: 'static>(generic_event: <T as Config<I>>::RuntimeEvent) {
    frame_system::Pallet::<T>::assert_last_event(generic_event.into());
}

fn prepare_activation<T: Config<I>, I: 'static>() -> BalanceOf<T, I> {
    setup_pot_account::<T, I>();
    T::SettlementPolicy::benchmark_prepare_activation();
    proposal_amount::<T, I>().saturating_mul(2u32.into())
}

fn activate_policy<T: Config<I>, I: 'static>() -> Result<BalanceOf<T, I>, BenchmarkError> {
    let reserve = prepare_activation::<T, I>();
    Treasury::<T, I>::activate_settlement_policy(RawOrigin::Root.into(), reserve)?;
    Ok(reserve)
}

fn spend_beneficiary<T: Config<I>, I: 'static>() -> T::Beneficiary
where
    T::Beneficiary: FromEntropy,
{
    T::Beneficiary::from_entropy(&mut [42u8; 32].as_slice()).unwrap()
}

fn queue_reserve_spend<T: Config<I>, I: 'static>() -> Result<BalanceOf<T, I>, BenchmarkError>
where
    T::Beneficiary: FromEntropy,
{
    activate_policy::<T, I>()?;
    let amount = proposal_amount::<T, I>();
    let beneficiary = T::BeneficiaryLookup::unlookup(spend_beneficiary::<T, I>());
    Treasury::<T, I>::spend_from_reserve(
        RawOrigin::Root.into(),
        amount,
        Box::new(beneficiary),
        None,
    )?;
    Ok(amount)
}

#[instance_benchmarks(where T::Beneficiary: FromEntropy)]
mod benchmarks {
    use super::*;

    /// This benchmark is short-circuited if `SpendOrigin` cannot provide
    /// a successful origin, in which case `spend` is un-callable and can use weight=0.
    #[benchmark]
    fn spend_local() -> Result<(), BenchmarkError> {
        let origin =
            T::SpendOrigin::try_successful_origin().map_err(|_| BenchmarkError::Weightless)?;
        let index = T::MaxApprovals::get() - 1;
        create_approved_proposals::<T, I>(index)?;
        let value = proposal_amount::<T, I>();
        let beneficiary: T::AccountId = account("local-beneficiary", index, SEED);
        let beneficiary_lookup = T::Lookup::unlookup(beneficiary.clone());

        #[extrinsic_call]
        _(origin as T::RuntimeOrigin, value, beneficiary_lookup);

        assert_last_event::<T, I>(
            Event::SpendApproved {
                proposal_index: index,
                amount: value,
                beneficiary,
            }
            .into(),
        );
        Ok(())
    }

    #[benchmark]
    fn remove_approval() -> Result<(), BenchmarkError> {
        let origin =
            T::RejectOrigin::try_successful_origin().map_err(|_| BenchmarkError::Weightless)?;
        let n = T::MaxApprovals::get();
        create_approved_proposals::<T, I>(n)?;

        #[extrinsic_call]
        _(origin as T::RuntimeOrigin, n - 1);

        assert_eq!(Approvals::<T, I>::get().len(), n as usize - 1);

        Ok(())
    }

    #[benchmark]
    fn reconcile_legacy_spends(p: Linear<1, MAX_LEGACY_SPEND_PROBES>) {
        T::SettlementPolicy::benchmark_prepare_activation();
        SpendCount::<T, I>::put(p);
        LegacySpendCursor::<T, I>::put(0);

        #[block]
        {
            Treasury::<T, I>::reconcile_legacy_spends();
        }

        assert_eq!(OutstandingCommitments::<T, I>::get(), Some(Zero::zero()));
        assert!(!LegacySpendCursor::<T, I>::exists());
    }

    #[benchmark]
    fn on_initialize_non_spend_unchanged() -> Result<(), BenchmarkError> {
        let now = 1u32.into();
        ensure!(now < T::SpendPeriod::get(), BenchmarkError::Skip);
        setup_pot_account::<T, I>();
        T::SettlementPolicy::benchmark_prepare_activation();
        let pot = Treasury::<T, I>::pot();
        T::Currency::deactivate(pot);
        Deactivated::<T, I>::put(pot);
        OutstandingCommitments::<T, I>::put(BalanceOf::<T, I>::zero());
        frame_system::Pallet::<T>::set_block_number(now);
        let event_count = frame_system::Pallet::<T>::event_count();

        #[block]
        {
            Treasury::<T, I>::on_initialize(now);
        }

        assert_eq!(Deactivated::<T, I>::get(), pot);
        assert_eq!(frame_system::Pallet::<T>::event_count(), event_count);
        Ok(())
    }

    #[benchmark]
    fn on_initialize_non_spend_changed() -> Result<(), BenchmarkError> {
        let now = 1u32.into();
        ensure!(now < T::SpendPeriod::get(), BenchmarkError::Skip);
        setup_pot_account::<T, I>();
        T::SettlementPolicy::benchmark_prepare_activation();
        let pot = Treasury::<T, I>::pot();
        let previous = pot / 2u32.into();
        T::Currency::deactivate(previous);
        Deactivated::<T, I>::put(previous);
        OutstandingCommitments::<T, I>::put(BalanceOf::<T, I>::zero());
        frame_system::Pallet::<T>::set_block_number(now);

        #[block]
        {
            Treasury::<T, I>::on_initialize(now);
        }

        assert_eq!(Deactivated::<T, I>::get(), pot);
        assert_last_event::<T, I>(
            Event::UpdatedInactive {
                reactivated: previous,
                deactivated: pot,
            }
            .into(),
        );
        Ok(())
    }

    #[benchmark]
    fn on_initialize_proposals(
        p: Linear<0, { T::MaxApprovals::get() }>,
    ) -> Result<(), BenchmarkError> {
        setup_pot_account::<T, _>();
        T::SettlementPolicy::benchmark_prepare_activation();
        OutstandingCommitments::<T, I>::put(BalanceOf::<T, I>::zero());
        create_approved_proposals::<T, _>(p)?;
        let now = T::SpendPeriod::get();
        frame_system::Pallet::<T>::set_block_number(now);

        #[block]
        {
            Treasury::<T, I>::on_initialize(now);
        }

        assert!(Approvals::<T, I>::get().is_empty());
        if p != 0 {
            let beneficiary = account("beneficiary", p - 1, SEED);
            assert_eq!(
                T::Currency::free_balance(&beneficiary),
                proposal_amount::<T, I>(),
            );
        }
        assert!(SettlementReserve::<T, I>::get().is_none());

        Ok(())
    }

    #[benchmark]
    fn on_initialize_settlement(
        p: Linear<0, { T::MaxApprovals::get() }>,
    ) -> Result<(), BenchmarkError> {
        let amount = queue_reserve_spend::<T, I>()?;
        create_approved_proposals::<T, I>(p)?;
        let now = T::SpendPeriod::get();
        frame_system::Pallet::<T>::set_block_number(now);

        #[block]
        {
            Treasury::<T, I>::on_initialize(now);
        }

        assert!(Approvals::<T, I>::get().is_empty());
        if p != 0 {
            let beneficiary = account("beneficiary", p - 1, SEED);
            assert_eq!(
                T::Currency::free_balance(&beneficiary),
                proposal_amount::<T, I>(),
            );
        }
        assert_eq!(OutstandingCommitments::<T, I>::get(), Some(amount));
        assert_eq!(SettlementReserve::<T, I>::get(), Some(amount));
        Ok(())
    }

    #[benchmark]
    fn on_initialize_settlement_blocked() -> Result<(), BenchmarkError> {
        let amount = queue_reserve_spend::<T, I>()?;
        let n = T::MaxApprovals::get();
        create_approved_proposals::<T, I>(n)?;
        let pot = Treasury::<T, I>::account_id();
        // Leave a positive pot to exercise inactive issuance updates as well as the shortfall.
        let free = T::Currency::minimum_balance().saturating_add(amount);
        let _ = T::Currency::make_free_balance_be(&pot, free);
        let now = T::SpendPeriod::get();
        frame_system::Pallet::<T>::set_block_number(now);
        let weight;

        #[block]
        {
            weight = Treasury::<T, I>::on_initialize(now);
        }

        assert_eq!(weight, T::WeightInfo::on_initialize_settlement_blocked());
        assert_eq!(T::Currency::free_balance(&pot), free);
        assert_eq!(Deactivated::<T, I>::get(), amount);
        assert_eq!(Approvals::<T, I>::get().len(), n as usize);
        assert!(Proposals::<T, I>::contains_key(n - 1));
        assert_eq!(OutstandingCommitments::<T, I>::get(), Some(amount));
        assert_eq!(SettlementReserve::<T, I>::get(), Some(amount));
        Ok(())
    }

    #[benchmark]
    fn activate_settlement_policy() {
        let reserve = prepare_activation::<T, I>();

        #[extrinsic_call]
        _(RawOrigin::Root, reserve);

        assert_eq!(SettlementReserve::<T, I>::get(), Some(reserve));
        assert_eq!(OutstandingCommitments::<T, I>::get(), Some(Zero::zero()));
    }

    #[benchmark]
    fn spend_from_reserve() -> Result<(), BenchmarkError> {
        let reserve = activate_policy::<T, I>()?;
        let amount = proposal_amount::<T, I>();
        let beneficiary = spend_beneficiary::<T, I>();
        let lookup = T::BeneficiaryLookup::unlookup(beneficiary.clone());

        #[extrinsic_call]
        _(RawOrigin::Root, amount, Box::new(lookup), None);

        assert_eq!(OutstandingCommitments::<T, I>::get(), Some(amount));
        assert_eq!(SettlementReserve::<T, I>::get(), Some(reserve - amount));
        assert_eq!(Spends::<T, I>::get(0).unwrap().beneficiary, beneficiary);
        Ok(())
    }

    #[benchmark]
    fn increase_reserve() -> Result<(), BenchmarkError> {
        // The fixture leaves an equal nonzero reserve and outstanding commitment.
        let amount = queue_reserve_spend::<T, I>()?;
        let reserve = amount.saturating_add(amount);

        #[extrinsic_call]
        _(RawOrigin::Root, amount);

        assert_eq!(OutstandingCommitments::<T, I>::get(), Some(amount));
        assert_eq!(SettlementReserve::<T, I>::get(), Some(reserve));
        assert_last_event::<T, I>(Event::ReserveIncreased { amount, reserve }.into());
        Ok(())
    }

    #[benchmark]
    fn spend_first() -> Result<(), BenchmarkError> {
        let origin =
            T::SpendOrigin::try_successful_origin().map_err(|_| BenchmarkError::Weightless)?;
        T::SettlementPolicy::benchmark_prepare_activation();
        let native = proposal_amount::<T, I>();
        let (asset, amount) =
            T::SettlementPolicy::native_to_asset(native).ok_or("Missing native asset")?;
        let beneficiary = T::BeneficiaryLookup::unlookup(spend_beneficiary::<T, I>());
        assert!(!OutstandingCommitments::<T, I>::exists());

        #[extrinsic_call]
        spend(
            origin as T::RuntimeOrigin,
            Box::new(asset),
            amount,
            Box::new(beneficiary),
            None,
        );

        assert_eq!(OutstandingCommitments::<T, I>::get(), Some(native));
        assert!(Spends::<T, I>::contains_key(0));
        Ok(())
    }

    /// This benchmark is short-circuited if `SpendOrigin` cannot provide
    /// a successful origin, in which case `spend` is un-callable and can use weight=0.
    #[benchmark]
    fn spend() -> Result<(), BenchmarkError> {
        let origin =
            T::SpendOrigin::try_successful_origin().map_err(|_| BenchmarkError::Weightless)?;
        let reserve = activate_policy::<T, I>()?;
        let native_amount = proposal_amount::<T, I>();
        let (asset_kind, amount) =
            T::SettlementPolicy::native_to_asset(native_amount).ok_or("Missing native asset")?;
        let beneficiary = spend_beneficiary::<T, I>();
        let beneficiary_lookup = T::BeneficiaryLookup::unlookup(beneficiary.clone());

        #[extrinsic_call]
        _(
            origin as T::RuntimeOrigin,
            Box::new(asset_kind.clone()),
            amount,
            Box::new(beneficiary_lookup),
            None,
        );

        let valid_from = frame_system::Pallet::<T>::block_number();
        let expire_at = valid_from.saturating_add(T::PayoutPeriod::get());
        assert_last_event::<T, I>(
            Event::AssetSpendApproved {
                index: 0,
                asset_kind,
                amount,
                beneficiary,
                valid_from,
                expire_at,
            }
            .into(),
        );
        assert_eq!(OutstandingCommitments::<T, I>::get(), Some(native_amount));
        assert_eq!(SettlementReserve::<T, I>::get(), Some(reserve));
        Ok(())
    }

    #[benchmark]
    fn payout() -> Result<(), BenchmarkError> {
        let reserve = queue_reserve_spend::<T, I>()?;
        let pot = Treasury::<T, I>::account_id();
        let free = T::Currency::free_balance(&pot);
        let caller: T::AccountId = account("caller", 0, SEED);

        #[extrinsic_call]
        _(RawOrigin::Signed(caller), 0u32);

        let id = match Spends::<T, I>::get(0).unwrap().status {
            PaymentState::Attempted { id, .. } => id,
            _ => panic!("No payout attempt made"),
        };
        assert_eq!(OutstandingCommitments::<T, I>::get(), Some(Zero::zero()));
        assert_eq!(SettlementReserve::<T, I>::get(), Some(reserve));
        assert_eq!(T::Currency::free_balance(&pot), free - reserve);
        assert_last_event::<T, I>(
            Event::Paid {
                index: 0,
                payment_id: id,
            }
            .into(),
        );

        Ok(())
    }

    #[benchmark]
    fn check_status() -> Result<(), BenchmarkError> {
        let reserve = queue_reserve_spend::<T, I>()?;
        let expiry = Spends::<T, I>::get(0).unwrap().expire_at;
        frame_system::Pallet::<T>::set_block_number(expiry.saturating_add(1u32.into()));
        let caller: T::AccountId = account("caller", 0, SEED);

        #[extrinsic_call]
        _(RawOrigin::Signed(caller), 0u32);

        assert!(Spends::<T, I>::get(0).is_none());
        assert_eq!(OutstandingCommitments::<T, I>::get(), Some(Zero::zero()));
        assert_eq!(SettlementReserve::<T, I>::get(), Some(reserve));

        Ok(())
    }

    #[benchmark]
    fn void_spend() -> Result<(), BenchmarkError> {
        let origin =
            T::RejectOrigin::try_successful_origin().map_err(|_| BenchmarkError::Weightless)?;
        let reserve = queue_reserve_spend::<T, I>()?;

        #[extrinsic_call]
        _(origin as T::RuntimeOrigin, 0u32);

        assert!(Spends::<T, I>::get(0).is_none());
        assert_eq!(OutstandingCommitments::<T, I>::get(), Some(Zero::zero()));
        assert_eq!(SettlementReserve::<T, I>::get(), Some(reserve));
        Ok(())
    }

    impl_benchmark_test_suite!(
        Treasury,
        crate::tests::ExtBuilder::default().build(),
        crate::tests::Test
    );

    mod no_spend_origin_tests {
        use super::*;

        impl_benchmark_test_suite!(
            Treasury,
            crate::tests::ExtBuilder::default()
                .spend_origin_successful_origin_err()
                .build(),
            crate::tests::Test,
            benchmarks_path = benchmarking
        );
    }
}
