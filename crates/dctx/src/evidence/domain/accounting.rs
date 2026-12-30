// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali
//! Provider-neutral usage normalization and exact, basis-specific cost accounting.

use std::{collections::BTreeMap, num::NonZeroU64};

const MAX_RECEIPTS: usize = 4_096;
const MAX_RECEIPT_ID_BYTES: usize = 128;

/// Pricing input or accounting failure.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum AccountingError {
    /// Malformed identifier, invalid currency or incompatible rate card or receipt basis.
    Invalid,
    /// Inclusive input counters cannot account for their reported subsets.
    CounterMismatch,
    /// An existing receipt identity has a different value.
    Conflict,
    /// Receipt retention is at capacity. The host must preserve deduplication before rollover.
    Limit,
    /// A checked monetary operation exceeded its representable range.
    Overflow,
}

/// Three-letter uppercase currency code, with amounts expressed in its minor unit.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Currency([u8; 3]);

impl Currency {
    /// Creates a syntactically valid code supplied by the accounting host.
    pub fn new(code: [u8; 3]) -> Result<Self, AccountingError> {
        if code.iter().all(u8::is_ascii_uppercase) {
            Ok(Self(code))
        } else {
            Err(AccountingError::Invalid)
        }
    }

    /// Returns the declared currency code.
    pub fn code(self) -> [u8; 3] {
        self.0
    }
}

/// Keep each accounting basis in an independent ledger.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum ChargeBasis {
    /// Direct cost reported by the host from a billing record.
    Observed,
    /// Equivalent charge at a versioned rate card.
    ListPrice,
    /// Explicit monetary allocation under a subscription.
    SubscriptionAllocation,
    /// Forecast at an independently chosen rate card.
    Forecast,
}

/// Provider input counter convention, after mapping by a versioned accounting adapter.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum InputCount {
    /// Provider total includes both cached subsets.
    Inclusive(u64),
    /// Provider already reports uncached input as a disjoint count.
    Disjoint(u64),
    /// Provider has not supplied an input count.
    Unknown,
}

/// Receipt counters. Use `Some(0)` only for a known zero or an inapplicable category.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct UsageCounters {
    /// Uncached count or inclusive input total, according to the adapter.
    pub input: InputCount,
    /// Input tokens billed as cache reads.
    pub cache_read: Option<u64>,
    /// Input tokens billed as cache writes.
    pub cache_write: Option<u64>,
    /// Output tokens.
    pub output: Option<u64>,
}

impl UsageCounters {
    /// Returns uncached, cache-read, cache-write and output quantities in that order.
    ///
    /// An unknown counter leaves the result unknown. Known impossible inclusive
    /// subsets return an error even if other counters are still unknown.
    pub fn normalize(self) -> Result<Option<[u64; 4]>, AccountingError> {
        let uncached = match self.input {
            InputCount::Inclusive(total) => total
                .checked_sub(self.cache_read.unwrap_or(0))
                .and_then(|remaining| remaining.checked_sub(self.cache_write.unwrap_or(0)))
                .ok_or(AccountingError::CounterMismatch)?,
            InputCount::Disjoint(count) => count,
            InputCount::Unknown => return Ok(None),
        };
        Ok(match (self.cache_read, self.cache_write, self.output) {
            (Some(read), Some(write), Some(output)) => Some([uncached, read, write, output]),
            _ => None,
        })
    }
}

/// Exact rates and fixed fee with a shared denominator in currency minor units.
///
/// Hosts supply the rate card active for the entire ledger. Measure attempts with
/// different cards independently and combine only after the appropriate billing boundary.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RateCard {
    /// Rate numerators in normalized counter order.
    pub rate_numerators: [u64; 4],
    /// Fixed fee numerator added once per admitted receipt.
    pub fixed_numerator: u64,
    /// Nonzero common denominator for rates and fixed fee.
    pub denominator: NonZeroU64,
}

impl RateCard {
    fn numerator(self, quantities: [u64; 4]) -> Result<u128, AccountingError> {
        quantities.into_iter().zip(self.rate_numerators).try_fold(
            u128::from(self.fixed_numerator),
            |total, (quantity, rate)| {
                total
                    .checked_add(u128::from(quantity) * u128::from(rate))
                    .ok_or(AccountingError::Overflow)
            },
        )
    }
}

/// Explicit rounding at the caller's billing boundary.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Rounding {
    /// Round toward zero.
    Down,
    /// Round to the next whole minor unit when a fraction remains.
    Up,
    /// Round to the nearest minor unit, using an even result at a tie.
    HalfEven,
}

/// Exact nonnegative monetary amount with explicit basis and currency.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Charge {
    currency: Currency,
    basis: ChargeBasis,
    numerator: u128,
    denominator: NonZeroU64,
}

impl Charge {
    /// Returns the amount's currency.
    pub fn currency(self) -> Currency {
        self.currency
    }

    /// Returns the accounting basis.
    pub fn basis(self) -> ChargeBasis {
        self.basis
    }

    /// Returns the exact numerator and nonzero denominator in minor units.
    pub fn minor_unit_ratio(self) -> (u128, NonZeroU64) {
        (self.numerator, self.denominator)
    }

    /// Converts the exact ratio to minor units under a specified rounding rule.
    pub fn round(self, rule: Rounding) -> u128 {
        let denominator = u128::from(self.denominator.get());
        let whole = self.numerator / denominator;
        let remainder = self.numerator % denominator;
        let round_up = match rule {
            Rounding::Down => false,
            Rounding::Up => remainder != 0,
            Rounding::HalfEven => {
                remainder * 2 > denominator || (remainder * 2 == denominator && whole % 2 == 1)
            }
        };
        // A nonzero remainder implies the whole part is less than u128::MAX.
        whole + u128::from(round_up)
    }
}

/// Raw, already mapped receipt value at the chosen accounting basis.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum ReceiptValue {
    /// A usage receipt priced using the ledger's rate card.
    Usage(UsageCounters),
    /// An exact observed charge or subscription allocation in minor units.
    MinorUnits(u128),
    /// No eligible usage or amount was received for this attempt.
    Missing,
}

/// Outcome of an atomic receipt admission.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum ReceiptStatus {
    /// This receipt was admitted, with a known or unknown value.
    Recorded,
    /// The same raw receipt value was already accounted for.
    Duplicate,
}

/// Bounded in-memory receipt reducer for one currency, accounting basis and rate card.
///
/// The host owns the receipt namespace and durable deduplication across ledgers,
/// the retry authorization decision, and any outstanding financial exposure.
pub struct ReceiptLedger {
    currency: Currency,
    basis: ChargeBasis,
    rates: Option<RateCard>,
    capacity: usize,
    receipts: BTreeMap<String, (ReceiptValue, Option<u128>)>,
    known_numerator: u128,
    has_unknown: bool,
}

impl ReceiptLedger {
    /// Starts an empty ledger. List price and forecast require a rate card.
    ///
    /// Observed and allocated costs require an explicit amount from the host.
    /// The retention cap is between 1 and 4,096 receipts. No receipt is evicted.
    pub fn new(
        currency: Currency,
        basis: ChargeBasis,
        rates: Option<RateCard>,
        max_receipts: usize,
    ) -> Result<Self, AccountingError> {
        if !(1..=MAX_RECEIPTS).contains(&max_receipts)
            || rates.is_some() != matches!(basis, ChargeBasis::ListPrice | ChargeBasis::Forecast)
        {
            return Err(AccountingError::Invalid);
        }
        Ok(Self {
            currency,
            basis,
            rates,
            capacity: max_receipts,
            receipts: BTreeMap::new(),
            known_numerator: 0,
            has_unknown: false,
        })
    }

    /// Records the raw value under its opaque, host-scoped identity.
    ///
    /// Exact replay remains idempotent at capacity. Conflicting and overflowing
    /// records never change the ledger.
    pub fn record(
        &mut self,
        receipt_id: &str,
        value: ReceiptValue,
    ) -> Result<ReceiptStatus, AccountingError> {
        if receipt_id.is_empty() || receipt_id.len() > MAX_RECEIPT_ID_BYTES {
            return Err(AccountingError::Invalid);
        }
        if let Some((previous, _)) = self.receipts.get(receipt_id) {
            return if *previous == value {
                Ok(ReceiptStatus::Duplicate)
            } else {
                Err(AccountingError::Conflict)
            };
        }
        if self.receipts.len() >= self.capacity {
            return Err(AccountingError::Limit);
        }
        let numerator = match (self.rates, value) {
            (Some(rates), ReceiptValue::Usage(usage)) => usage
                .normalize()?
                .map(|counts| rates.numerator(counts))
                .transpose()?,
            (None, ReceiptValue::MinorUnits(amount)) => Some(amount),
            (_, ReceiptValue::Missing) => None,
            _ => return Err(AccountingError::Invalid),
        };
        let updated = self
            .known_numerator
            .checked_add(numerator.unwrap_or(0))
            .ok_or(AccountingError::Overflow)?;
        self.receipts
            .insert(receipt_id.to_owned(), (value, numerator));
        self.known_numerator = updated;
        self.has_unknown |= numerator.is_none();
        Ok(ReceiptStatus::Recorded)
    }

    /// Returns the exact charge for an identified, completely known receipt.
    ///
    /// Use `contains_receipt` to distinguish an admitted unknown charge from an absent receipt.
    pub fn receipt_charge(&self, receipt_id: &str) -> Option<Charge> {
        self.receipts
            .get(receipt_id)
            .and_then(|(_, amount)| *amount)
            .map(|amount| self.charge(amount))
    }

    /// Returns whether a raw receipt has been admitted, even if its charge is unknown.
    pub fn contains_receipt(&self, receipt_id: &str) -> bool {
        self.receipts.contains_key(receipt_id)
    }

    /// Returns the exact aggregate when at least one receipt exists and all costs are known.
    ///
    /// Apply rounding here only if the billing boundary is aggregate. For per-attempt
    /// rounding use the individual receipt charges.
    pub fn total(&self) -> Option<Charge> {
        (!self.receipts.is_empty() && !self.has_unknown).then(|| self.charge(self.known_numerator))
    }

    fn charge(&self, numerator: u128) -> Charge {
        Charge {
            currency: self.currency,
            basis: self.basis,
            numerator,
            denominator: self
                .rates
                .map_or(NonZeroU64::MIN, |rates| rates.denominator),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::evidence::domain::accounting::*;
    use std::num::NonZeroU64;

    fn usage(input: InputCount) -> ReceiptValue {
        ReceiptValue::Usage(UsageCounters {
            input,
            cache_read: Some(70),
            cache_write: Some(10),
            output: Some(5),
        })
    }

    fn currency() -> Currency {
        Currency::new(*b"USD").unwrap()
    }

    fn ledger() -> ReceiptLedger {
        let rates = RateCard {
            rate_numerators: [10, 2, 15, 20],
            fixed_numerator: 0,
            denominator: NonZeroU64::MIN,
        };
        ReceiptLedger::new(currency(), ChargeBasis::ListPrice, Some(rates), 2).unwrap()
    }

    #[test]
    fn bill_vectors_distinguish_missing_and_two_conventions() {
        assert_eq!(ledger().total(), None);
        let inclusive = usage(InputCount::Inclusive(100));
        let disjoint = usage(InputCount::Disjoint(20));
        let mut inclusive_ledger = ledger();
        assert_eq!(
            inclusive_ledger.record("r1", inclusive),
            Ok(ReceiptStatus::Recorded)
        );
        assert_eq!(inclusive_ledger.total().unwrap().round(Rounding::Down), 590);
        assert_eq!(
            inclusive_ledger.record("r1", disjoint),
            Err(AccountingError::Conflict)
        );
        assert_eq!(
            inclusive_ledger.record("r2", inclusive),
            Ok(ReceiptStatus::Recorded)
        );
        assert_eq!(
            inclusive_ledger.record("r3", inclusive),
            Err(AccountingError::Limit)
        );
        assert_eq!(
            inclusive_ledger.total().unwrap().round(Rounding::Down),
            1_180
        );

        let mut disjoint_ledger = ledger();
        assert_eq!(
            disjoint_ledger.record("r1", disjoint),
            Ok(ReceiptStatus::Recorded)
        );
        assert_eq!(
            disjoint_ledger.record("r1", disjoint),
            Ok(ReceiptStatus::Duplicate)
        );
        assert_eq!(disjoint_ledger.total().unwrap().round(Rounding::Down), 590);
    }

    #[test]
    fn unknown_and_impossible_counters_have_different_outcomes() {
        let mut ledger = ledger();
        let impossible = usage(InputCount::Inclusive(79));
        assert_eq!(
            ledger.record("r1", impossible),
            Err(AccountingError::CounterMismatch)
        );
        assert!(!ledger.contains_receipt("r1"));
        assert_eq!(
            ledger.record("r1", usage(InputCount::Unknown)),
            Ok(ReceiptStatus::Recorded)
        );
        assert!(ledger.contains_receipt("r1"));
        assert_eq!(ledger.receipt_charge("r1"), None);
        assert_eq!(
            ledger.record("r2", usage(InputCount::Inclusive(100))),
            Ok(ReceiptStatus::Recorded)
        );
        assert!(ledger.receipt_charge("r2").is_some());
        assert_eq!(ledger.total(), None);
        let partial = UsageCounters {
            input: InputCount::Inclusive(9),
            cache_read: None,
            cache_write: Some(10),
            output: None,
        };
        assert_eq!(partial.normalize(), Err(AccountingError::CounterMismatch));
    }

    #[test]
    fn exact_rate_arithmetic_rounds_only_at_the_selected_boundary() {
        let rates = RateCard {
            rate_numerators: [0; 4],
            fixed_numerator: 1,
            denominator: NonZeroU64::new(2).unwrap(),
        };
        let mut ledger =
            ReceiptLedger::new(currency(), ChargeBasis::Forecast, Some(rates), 3).unwrap();
        for id in ["first", "second", "third"] {
            ledger.record(id, usage(InputCount::Disjoint(0))).unwrap();
        }
        let first = ledger.receipt_charge("first").unwrap();
        assert_eq!(first.round(Rounding::HalfEven), 0);
        assert_eq!(first.round(Rounding::Up), 1);
        let total = ledger.total().unwrap();
        assert_eq!(total.round(Rounding::HalfEven), 2);
        assert_eq!(total.round(Rounding::Down), 1);
        assert_eq!(total.minor_unit_ratio(), (3, rates.denominator));
        assert_eq!(total.currency().code(), *b"USD");
        assert_eq!(total.basis(), ChargeBasis::Forecast);
    }

    #[test]
    fn observed_reports_are_separate_and_overflow_is_atomic() {
        let mut ledger = ReceiptLedger::new(currency(), ChargeBasis::Observed, None, 2).unwrap();
        assert_eq!(
            ledger.record("r1", usage(InputCount::Inclusive(100))),
            Err(AccountingError::Invalid)
        );
        assert_eq!(
            ledger.record("r1", ReceiptValue::MinorUnits(u128::MAX)),
            Ok(ReceiptStatus::Recorded)
        );
        assert_eq!(
            ledger.record("r2", ReceiptValue::MinorUnits(1)),
            Err(AccountingError::Overflow)
        );
        assert!(!ledger.contains_receipt("r2"));
        assert_eq!(ledger.total().unwrap().round(Rounding::Up), u128::MAX);
        assert_eq!(
            ledger.record("r2", ReceiptValue::Missing),
            Ok(ReceiptStatus::Recorded)
        );
        assert_eq!(ledger.total(), None);

        let rate = RateCard {
            rate_numerators: [u64::MAX; 4],
            fixed_numerator: 0,
            denominator: NonZeroU64::MIN,
        };
        assert_eq!(
            rate.numerator([u64::MAX; 4]),
            Err(AccountingError::Overflow)
        );
    }
}
