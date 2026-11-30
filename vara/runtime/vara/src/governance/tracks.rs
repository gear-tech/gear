// Copyright (C) Gear Technologies Inc.
// SPDX-License-Identifier: GPL-3.0-or-later WITH Classpath-exception-2.0

//! Track configurations for governance.
//!
//! Before reducing deciding limits or changing confirmation periods, check active
//! referenda and queues: an upgrade does not evict decisions or reset their deadlines.

#![allow(clippy::identity_op)]

use super::*;
use pallet_referenda::Curve;
use sp_arithmetic::SignedRounding;
use sp_runtime::{FixedI64, Perbill};

const fn percent(x: i32) -> FixedI64 {
    FixedI64::from_rational(x as u128, 100)
}

const fn reciprocal_support(delay: u128, level: FixedI64, floor: Perbill) -> Curve {
    let Curve::Reciprocal {
        factor, x_offset, ..
    } = Curve::make_reciprocal(delay, 28, level, percent(0), percent(50))
    else {
        unreachable!()
    };
    // Match threshold evaluation's rounding so the curve reaches the exact floor.
    let end = factor
        .checked_rounding_div(FixedI64::from_u32(1).add(x_offset), SignedRounding::Low)
        .expect("reciprocal support is defined at the end of the decision period");
    Curve::Reciprocal {
        factor,
        x_offset,
        y_offset: FixedI64::from_perbill(floor).sub(end),
    }
}

const APP_ROOT: Curve = Curve::make_reciprocal(4, 28, percent(80), percent(50), percent(100));
const SUP_ROOT: Curve = Curve::make_linear(28, 28, percent(5), percent(50));
const APP_STAKING_ADMIN: Curve = Curve::make_linear(17, 28, percent(50), percent(100));
const SUP_STAKING_ADMIN: Curve = reciprocal_support(12, percent(1), Perbill::from_percent(1));
const APP_TREASURER: Curve = Curve::make_reciprocal(4, 28, percent(80), percent(50), percent(100));
const SUP_TREASURER: Curve = Curve::make_linear(28, 28, percent(1), percent(50));
const APP_BRIDGE_ADMIN: Curve = Curve::make_reciprocal(
    8,            // Period delay (blocks)
    28,           // Period length (blocks)
    percent(85),  // Initial approval
    percent(60),  // Final approval
    percent(100), // Max approval
);
const SUP_BRIDGE_ADMIN: Curve = Curve::make_linear(14, 28, percent(10), percent(30));
const APP_BRIDGE_PAUSER: Curve = Curve::make_linear(
    6,           // Period delay (blocks)
    28,          // Period length (blocks)
    percent(75), // Start approval
    percent(75), // End approval
);
const SUP_BRIDGE_PAUSER: Curve = Curve::make_linear(14, 28, percent(10), percent(10));
const APP_FELLOWSHIP_ADMIN: Curve = Curve::make_linear(17, 28, percent(50), percent(100));
const SUP_FELLOWSHIP_ADMIN: Curve = reciprocal_support(12, percent(1), Perbill::from_percent(1));
const APP_GENERAL_ADMIN: Curve =
    Curve::make_reciprocal(4, 28, percent(80), percent(50), percent(100));
const SUP_GENERAL_ADMIN: Curve = reciprocal_support(7, percent(10), Perbill::from_parts(200_000));
const APP_REFERENDUM_CANCELLER: Curve = Curve::make_linear(17, 28, percent(50), percent(100));
const SUP_REFERENDUM_CANCELLER: Curve =
    reciprocal_support(12, percent(1), Perbill::from_parts(5_000_000));
const APP_REFERENDUM_KILLER: Curve = Curve::make_linear(17, 28, percent(50), percent(100));
const SUP_REFERENDUM_KILLER: Curve =
    reciprocal_support(12, percent(1), Perbill::from_parts(5_000_000));
const APP_SMALL_TIPPER: Curve = Curve::make_linear(10, 28, percent(50), percent(100));
const SUP_SMALL_TIPPER: Curve = reciprocal_support(1, percent(4), Perbill::from_parts(10_000));
const APP_BIG_TIPPER: Curve = Curve::make_linear(10, 28, percent(50), percent(100));
const SUP_BIG_TIPPER: Curve = reciprocal_support(8, percent(1), Perbill::from_parts(50_000));
const APP_SMALL_SPENDER: Curve = Curve::make_linear(17, 28, percent(50), percent(100));
const SUP_SMALL_SPENDER: Curve = reciprocal_support(12, percent(1), Perbill::from_parts(100_000));
const APP_MEDIUM_SPENDER: Curve = Curve::make_linear(23, 28, percent(50), percent(100));
const SUP_MEDIUM_SPENDER: Curve =
    reciprocal_support(16, percent(1), Perbill::from_parts(1_000_000));
const APP_BIG_SPENDER: Curve = Curve::make_linear(28, 28, percent(50), percent(100));
const SUP_BIG_SPENDER: Curve = reciprocal_support(20, percent(1), Perbill::from_parts(5_000_000));
const APP_WHITELISTED_CALLER: Curve =
    Curve::make_reciprocal(16, 28 * 24, percent(96), percent(50), percent(100));
const SUP_WHITELISTED_CALLER: Curve =
    Curve::make_reciprocal(1, 28, percent(20), percent(5), percent(50));

const TRACKS_DATA: [(u16, pallet_referenda::TrackInfo<Balance, BlockNumber>); 15] = [
    (
        0,
        pallet_referenda::TrackInfo {
            name: "root",
            max_deciding: 1,
            decision_deposit: 100_000 * ECONOMIC_UNITS,
            prepare_period: 2 * HOURS,
            decision_period: 14 * DAYS,
            confirm_period: 24 * HOURS,
            min_enactment_period: 24 * HOURS,
            min_approval: APP_ROOT,
            min_support: SUP_ROOT,
        },
    ),
    (
        1,
        pallet_referenda::TrackInfo {
            name: "whitelisted_caller",
            max_deciding: 100,
            decision_deposit: 10_000 * ECONOMIC_UNITS,
            prepare_period: 30 * MINUTES,
            decision_period: 14 * DAYS,
            confirm_period: 10 * MINUTES,
            min_enactment_period: 10 * MINUTES,
            min_approval: APP_WHITELISTED_CALLER,
            min_support: SUP_WHITELISTED_CALLER,
        },
    ),
    (
        10,
        pallet_referenda::TrackInfo {
            name: "staking_admin",
            max_deciding: 10,
            decision_deposit: 5_000 * ECONOMIC_UNITS,
            prepare_period: 2 * HOURS,
            decision_period: 14 * DAYS,
            confirm_period: 3 * HOURS,
            min_enactment_period: 10 * MINUTES,
            min_approval: APP_STAKING_ADMIN,
            min_support: SUP_STAKING_ADMIN,
        },
    ),
    (
        11,
        pallet_referenda::TrackInfo {
            name: "treasurer",
            max_deciding: 1,
            decision_deposit: 1_000 * ECONOMIC_UNITS,
            prepare_period: 2 * HOURS,
            decision_period: 14 * DAYS,
            confirm_period: 48 * HOURS,
            min_enactment_period: 24 * HOURS,
            min_approval: APP_TREASURER,
            min_support: SUP_TREASURER,
        },
    ),
    (
        12,
        pallet_referenda::TrackInfo {
            name: "fellowship_admin",
            max_deciding: 10,
            decision_deposit: 5_000 * ECONOMIC_UNITS,
            prepare_period: 2 * HOURS,
            decision_period: 14 * DAYS,
            confirm_period: 3 * HOURS,
            min_enactment_period: 10 * MINUTES,
            min_approval: APP_FELLOWSHIP_ADMIN,
            min_support: SUP_FELLOWSHIP_ADMIN,
        },
    ),
    (
        13,
        pallet_referenda::TrackInfo {
            name: "general_admin",
            max_deciding: 10,
            decision_deposit: 5_000 * ECONOMIC_UNITS,
            prepare_period: 2 * HOURS,
            decision_period: 14 * DAYS,
            confirm_period: 3 * HOURS,
            min_enactment_period: 10 * MINUTES,
            min_approval: APP_GENERAL_ADMIN,
            min_support: SUP_GENERAL_ADMIN,
        },
    ),
    (
        20,
        pallet_referenda::TrackInfo {
            name: "referendum_canceller",
            max_deciding: 1_000,
            decision_deposit: 10_000 * ECONOMIC_UNITS,
            prepare_period: 2 * HOURS,
            decision_period: 7 * DAYS,
            confirm_period: 3 * HOURS,
            min_enactment_period: 10 * MINUTES,
            min_approval: APP_REFERENDUM_CANCELLER,
            min_support: SUP_REFERENDUM_CANCELLER,
        },
    ),
    (
        21,
        pallet_referenda::TrackInfo {
            name: "referendum_killer",
            max_deciding: 1_000,
            decision_deposit: 50_000 * ECONOMIC_UNITS,
            prepare_period: 2 * HOURS,
            decision_period: 14 * DAYS,
            confirm_period: 3 * HOURS,
            min_enactment_period: 10 * MINUTES,
            min_approval: APP_REFERENDUM_KILLER,
            min_support: SUP_REFERENDUM_KILLER,
        },
    ),
    (
        30,
        pallet_referenda::TrackInfo {
            name: "small_tipper",
            max_deciding: 200,
            decision_deposit: ECONOMIC_UNITS,
            prepare_period: MINUTES,
            decision_period: 7 * DAYS,
            confirm_period: 10 * MINUTES,
            min_enactment_period: MINUTES,
            min_approval: APP_SMALL_TIPPER,
            min_support: SUP_SMALL_TIPPER,
        },
    ),
    (
        31,
        pallet_referenda::TrackInfo {
            name: "big_tipper",
            max_deciding: 100,
            decision_deposit: 10 * ECONOMIC_UNITS,
            prepare_period: 10 * MINUTES,
            decision_period: 7 * DAYS,
            confirm_period: HOURS,
            min_enactment_period: 10 * MINUTES,
            min_approval: APP_BIG_TIPPER,
            min_support: SUP_BIG_TIPPER,
        },
    ),
    (
        32,
        pallet_referenda::TrackInfo {
            name: "small_spender",
            max_deciding: 50,
            decision_deposit: 100 * ECONOMIC_UNITS,
            prepare_period: 4 * HOURS,
            decision_period: 14 * DAYS,
            confirm_period: 12 * HOURS,
            min_enactment_period: 24 * HOURS,
            min_approval: APP_SMALL_SPENDER,
            min_support: SUP_SMALL_SPENDER,
        },
    ),
    (
        33,
        pallet_referenda::TrackInfo {
            name: "medium_spender",
            max_deciding: 5,
            decision_deposit: 200 * ECONOMIC_UNITS,
            prepare_period: 4 * HOURS,
            decision_period: 14 * DAYS,
            confirm_period: 24 * HOURS,
            min_enactment_period: 24 * HOURS,
            min_approval: APP_MEDIUM_SPENDER,
            min_support: SUP_MEDIUM_SPENDER,
        },
    ),
    (
        34,
        pallet_referenda::TrackInfo {
            name: "big_spender",
            max_deciding: 3,
            decision_deposit: 400 * ECONOMIC_UNITS,
            prepare_period: 4 * HOURS,
            decision_period: 14 * DAYS,
            confirm_period: 48 * HOURS,
            min_enactment_period: 24 * HOURS,
            min_approval: APP_BIG_SPENDER,
            min_support: SUP_BIG_SPENDER,
        },
    ),
    (
        40,
        pallet_referenda::TrackInfo {
            name: "bridge_admin",
            max_deciding: 3,
            decision_deposit: 100_000 * ECONOMIC_UNITS,
            prepare_period: 4 * HOURS,
            decision_period: 14 * DAYS,
            confirm_period: 6 * HOURS,
            min_enactment_period: 1 * HOURS,
            min_approval: APP_BRIDGE_ADMIN,
            min_support: SUP_BRIDGE_ADMIN,
        },
    ),
    (
        41,
        pallet_referenda::TrackInfo {
            name: "bridge_pauser",
            max_deciding: 5,
            decision_deposit: 25_000 * ECONOMIC_UNITS,
            prepare_period: 3 * MINUTES,
            decision_period: 12 * HOURS,
            confirm_period: 1,
            min_enactment_period: 1,
            min_approval: APP_BRIDGE_PAUSER,
            min_support: SUP_BRIDGE_PAUSER,
        },
    ),
];

pub struct TracksInfo;

impl pallet_referenda::TracksInfo<Balance, BlockNumber> for TracksInfo {
    type Id = u16;
    type RuntimeOrigin = <RuntimeOrigin as frame_support::traits::OriginTrait>::PalletsOrigin;
    fn tracks() -> &'static [(Self::Id, pallet_referenda::TrackInfo<Balance, BlockNumber>)] {
        &TRACKS_DATA[..]
    }
    fn track_for(id: &Self::RuntimeOrigin) -> Result<Self::Id, ()> {
        if let Ok(system_origin) = frame_system::RawOrigin::try_from(id.clone()) {
            match system_origin {
                frame_system::RawOrigin::Root => Ok(0),
                frame_system::RawOrigin::Signed(signer) => {
                    if signer == GearEthBridgeAdminAccount::get() {
                        // bridge_admin
                        Ok(40)
                    } else if signer == GearEthBridgePauserAccount::get() {
                        // bridge_pauser
                        Ok(41)
                    } else {
                        Err(())
                    }
                }
                _ => Err(()),
            }
        } else if let Ok(custom_origin) = origins::Origin::try_from(id.clone()) {
            match custom_origin {
                origins::Origin::WhitelistedCaller => Ok(1),
                // General admin
                origins::Origin::StakingAdmin => Ok(10),
                origins::Origin::Treasurer => Ok(11),
                origins::Origin::FellowshipAdmin => Ok(12),
                origins::Origin::GeneralAdmin => Ok(13),
                // Referendum admins
                origins::Origin::ReferendumCanceller => Ok(20),
                origins::Origin::ReferendumKiller => Ok(21),
                // Limited treasury spenders
                origins::Origin::SmallTipper => Ok(30),
                origins::Origin::BigTipper => Ok(31),
                origins::Origin::SmallSpender => Ok(32),
                origins::Origin::MediumSpender => Ok(33),
                origins::Origin::BigSpender => Ok(34),
                _ => Err(()),
            }
        } else {
            Err(())
        }
    }
}
pallet_referenda::impl_tracksinfo_get!(TracksInfo, Balance, BlockNumber);

#[cfg(test)]
mod tests {
    use super::*;
    use pallet_referenda::TracksInfo as _;

    #[test]
    fn treasury_tracks_use_the_configured_support_and_limits() {
        let halfway = Perbill::from_percent(50);
        for (id, floor, midpoint) in [
            (0, 50_000_000, 275_000_000),
            (10, 10_000_000, 17_537_688),
            (11, 10_000_000, 255_000_000),
            (12, 10_000_000, 17_537_688),
            (13, 200_000, 38_661_539),
            (20, 5_000_000, 12_537_688),
            (21, 5_000_000, 12_537_688),
            (30, 10_000, 1_615_137),
            (31, 50_000, 4_098_584),
            (32, 100_000, 7_637_688),
            (33, 1_000_000, 14_245_035),
            (34, 5_000_000, 29_271_847),
        ] {
            let curve = &TracksInfo::info(id).unwrap().min_support;
            assert_eq!(
                curve.threshold(Perbill::one()).deconstruct(),
                floor,
                "track {id}"
            );
            assert_eq!(
                curve.threshold(halfway).deconstruct(),
                midpoint,
                "track {id}"
            );
        }

        let anchor = Perbill::from_rational(12u32, 28);
        for (id, support) in [
            (10, 20_000_000),
            (12, 20_000_000),
            (20, 15_000_000),
            (21, 15_000_000),
        ] {
            let curve = &TracksInfo::info(id).unwrap().min_support;
            assert_eq!(curve.threshold(anchor).deconstruct(), support, "track {id}");
        }
        for (id, limit) in [(11, 1), (20, 1_000), (21, 1_000), (33, 5), (34, 3)] {
            assert_eq!(
                TracksInfo::info(id).unwrap().max_deciding,
                limit,
                "track {id}"
            );
        }
        assert_eq!(TracksInfo::info(11).unwrap().confirm_period, 48 * HOURS);
        assert_eq!(
            TracksInfo::info(1).unwrap().min_enactment_period,
            10 * MINUTES
        );
    }

    #[test]
    fn treasury_tracks_curves_are_monotone_and_inclusive() {
        for (id, track) in TRACKS_DATA {
            let period = track.decision_period;
            assert!(period > 0, "track {id} has no decision period");
            for (name, curve) in [
                ("approval", track.min_approval),
                ("support", track.min_support),
            ] {
                let mut previous = Perbill::one();
                for elapsed in 0..=period {
                    let progress = Perbill::from_rational(elapsed, period);
                    let threshold = curve.threshold(progress);
                    assert!(
                        threshold <= previous,
                        "track {id} {name} threshold rose at block {elapsed}",
                    );
                    previous = threshold;
                }
                for elapsed in [0, period / 2, period] {
                    let progress = Perbill::from_rational(elapsed, period);
                    let threshold = curve.threshold(progress);
                    assert!(
                        curve.passing(progress, threshold),
                        "track {id} {name} rejected equality at block {elapsed}",
                    );
                    if let Some(below) = threshold.deconstruct().checked_sub(1) {
                        assert!(
                            !curve.passing(progress, Perbill::from_parts(below)),
                            "track {id} {name} accepted one part below at block {elapsed}",
                        );
                    }
                }
            }
        }
    }
}
