# Treasury Pallet

The Treasury pallet provides a "pot" of funds that can be managed by stakeholders in the system and
a structure for making spending proposals from this pot.

## Overview

The Treasury Pallet itself provides the pot to store funds, and a means for stakeholders to propose,
approve, and deny expenditures. The chain will need to provide a method (e.g.inflation, fees) for
collecting funds.

By way of example, the Council could vote to fund the Treasury with a portion of the block reward
and use the funds to pay developers.

### Terminology

- **Proposal:** A suggestion to allocate funds from the pot to a beneficiary.
- **Beneficiary:** An account who will receive the funds from a proposal if the proposal is
  approved.
- **Pot:** Unspent funds accumulated by the treasury pallet.

## Interface

### Dispatchable Functions

General spending/proposal protocol:
- `spend_local` - Propose and approve a spend of treasury funds, enables the
  creation of spends using the native currency of the chain, utilizing the funds
  stored in the pot
- `spend` - Propose and approve a spend of treasury funds, allows spending any
  asset kind managed by the treasury
- `remove_approval` - Force a previously approved proposal to be removed from
  the approval queue
- `payout` - Claim a spend
- `check_status` - Check the status of the spend and remove it from the storage
  if processed
- `void_spend` - Void previously approved spend
- `activate_settlement_policy` - Root permanently enables liquid backing for
  native spends and sets the protected reserve.
- `spend_from_reserve` - Root commits an exact amount from the reserve to a
  beneficiary. The beneficiary is paid through the usual `payout` call.
- `increase_reserve` - After activation, Root may add uncommitted transferable
  funds to the reserve. This moves no funds and leaves unpaid commitments unchanged.

Vara starts tracking unpaid native spends once all pre-upgrade `Spends` entries
have been cleared and the chain has verified their absence. This may take
additional blocks after the last legacy spend is cleared. During the pilot,
`spend` does not require liquid backing.
After activation, `spend` and `payout` must leave enough transferable balance
to cover all remaining commitments and the reserve. Legacy `spend_local`
approvals can still queue without backing; periodic awards and bounties use
only the surplus at settlement.

Expiry alone does not release a commitment. For an unpaid, reserve-funded
spend, an authorized `void_spend` or a signed `check_status` after the expiry
block releases the commitment without refilling the reserve.

## Release

Polkadot SDK stable2409
