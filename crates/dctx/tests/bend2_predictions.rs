// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali
//! Replay the Bend 2 prediction table through the public evidence APIs.
#![cfg(feature = "evidence")]
#![forbid(unsafe_code)]

use dctx::evidence::{
    accounting::{
        AccountingError, ChargeBasis, Currency, InputCount, RateCard, ReceiptLedger, ReceiptStatus,
        ReceiptValue, UsageCounters,
    },
    delivery::{
        AckStatus, DeliveryError, LeaseVerifier, ReceiverLedger, ReferenceCheck, ReferenceMode,
    },
};
use std::num::NonZeroU64;

const TABLE: &str = include_str!("../../../docs/formal/dctx-evidence/bend2/predictions.txt");
const PAYLOAD: &str =
    "chunk:v1:sha256:012345678901234567890123456789012345678901234567890123456789abcd:7";

struct Lease(Option<u64>);

impl LeaseVerifier for Lease {
    fn verify(&self, _: &ReferenceCheck<'_>) -> Option<u64> {
        self.0
    }
}

fn reference(stage: u32, binding: u32, now: u32, until: u32, lease: u32) -> Vec<u32> {
    let mut origin = ReceiverLedger::new(1).unwrap();
    let grant = origin.register("reader", "project/purpose").unwrap();
    let offer = origin.prepare_offer(&grant, &[PAYLOAD], 0, 20).unwrap();
    if stage >= 1 {
        origin.commit_offer(&grant, offer, 1).unwrap();
    }
    if stage == 2 {
        assert_eq!(
            origin.ack(&grant, offer, &[PAYLOAD], 2),
            Ok(AckStatus::Recorded)
        );
    }

    let current = if matches!(binding, 1 | 2) {
        let current = origin.reset(&grant, 3).unwrap();
        assert_eq!(current.epoch(), grant.epoch() + 1);
        current
    } else {
        grant.clone()
    };
    let mut reconnect = ReceiverLedger::new(2).unwrap();
    let ledger = if binding == 3 {
        reconnect.register("reader", "project/purpose").unwrap();
        &mut reconnect
    } else {
        &mut origin
    };

    let claim = ledger.can_reference(
        if binding == 1 { &current } else { &grant },
        PAYLOAD,
        ReferenceMode::Reconstructible,
        u64::from(now),
        u64::from(until),
        &Lease((lease != 0).then_some(u64::from(lease))),
    );
    vec![match claim {
        Ok(false) => 0,
        Ok(true) => 1,
        Err(DeliveryError::Invalid) => 2,
        Err(DeliveryError::Stale) => 3,
        other => panic!("unexpected reference result: {other:?}"),
    }]
}

fn acknowledge(transferred: u32, now: u32, expiry: u32) -> Vec<u32> {
    let mut ledger = ReceiverLedger::new(1).unwrap();
    let grant = ledger.register("reader", "project/purpose").unwrap();
    let offer = ledger
        .prepare_offer(&grant, &[PAYLOAD], 0, u64::from(expiry))
        .unwrap();
    if transferred == 1 {
        ledger.commit_offer(&grant, offer, 1).unwrap();
    }
    vec![
        match ledger.ack(&grant, offer, &[PAYLOAD], u64::from(now)) {
            Ok(AckStatus::Recorded) => 4,
            Err(DeliveryError::Stale) => 3,
            other => panic!("unexpected acknowledgement: {other:?}"),
        },
    ]
}

fn status(result: Result<ReceiptStatus, AccountingError>) -> u32 {
    match result {
        Ok(ReceiptStatus::Recorded) => 4,
        Err(AccountingError::Overflow) => 5,
        Err(AccountingError::CounterMismatch) => 6,
        other => panic!("unexpected accounting result: {other:?}"),
    }
}

fn amount(mut value: u128, status: u32) -> Vec<u32> {
    let mut encoded = vec![status];
    for _ in 0..8 {
        encoded.push(u32::from((value & u128::from(u16::MAX)) as u16));
        value >>= 16;
    }
    encoded
}

fn full_width(value: u32, maximum: u128) -> u128 {
    if value == u32::MAX {
        maximum
    } else {
        u128::from(value)
    }
}

fn observed(prior: u32, increment: u32) -> Vec<u32> {
    let mut ledger = ReceiptLedger::new(
        Currency::new(*b"USD").unwrap(),
        ChargeBasis::Observed,
        None,
        2,
    )
    .unwrap();
    assert_eq!(
        ledger.record(
            "before",
            ReceiptValue::MinorUnits(full_width(prior, u128::MAX))
        ),
        Ok(ReceiptStatus::Recorded)
    );
    let admission = ledger.record(
        "after",
        ReceiptValue::MinorUnits(full_width(increment, u128::MAX)),
    );
    assert_eq!(ledger.contains_receipt("after"), admission.is_ok());
    amount(
        ledger.total().unwrap().minor_unit_ratio().0,
        status(admission),
    )
}

fn usage_ledger(rates: [u64; 4]) -> ReceiptLedger {
    let rates = RateCard {
        rate_numerators: rates,
        fixed_numerator: 0,
        denominator: NonZeroU64::MIN,
    };
    ReceiptLedger::new(
        Currency::new(*b"USD").unwrap(),
        ChargeBasis::ListPrice,
        Some(rates),
        2,
    )
    .unwrap()
}

fn priced(left: u32, right: u32, rate: u32) -> Vec<u32> {
    let counter = |value| u64::try_from(full_width(value, u128::from(u64::MAX))).unwrap();
    let mut ledger = usage_ledger([counter(rate), counter(rate), 0, 0]);
    let admission = ledger.record(
        "priced",
        ReceiptValue::Usage(UsageCounters {
            input: InputCount::Disjoint(counter(left)),
            cache_read: Some(counter(right)),
            cache_write: Some(0),
            output: Some(0),
        }),
    );
    assert_eq!(ledger.contains_receipt("priced"), admission.is_ok());
    amount(
        ledger
            .total()
            .map_or(0, |charge| charge.minor_unit_ratio().0),
        status(admission),
    )
}

fn inclusive(total: u32, read: u32, write: u32) -> Vec<u32> {
    let mut ledger = usage_ledger([10, 2, 15, 0]);
    let admission = ledger.record(
        "inclusive",
        ReceiptValue::Usage(UsageCounters {
            input: InputCount::Inclusive(u64::from(total)),
            cache_read: Some(u64::from(read)),
            cache_write: Some(u64::from(write)),
            output: Some(0),
        }),
    );
    assert_eq!(ledger.contains_receipt("inclusive"), admission.is_ok());
    vec![
        status(admission),
        u32::try_from(
            ledger
                .total()
                .map_or(0, |charge| charge.minor_unit_ratio().0),
        )
        .unwrap(),
    ]
}

#[test]
fn bend2_prediction_table() {
    // Bend prints a list of pairs. Each pair contains two lists of U32 literals.
    let json = TABLE.replace('(', "[").replace(')', "]");
    let rows: Vec<(Vec<u32>, Vec<u32>)> =
        serde_json::from_str(&json).expect("Bend 2 list of input/output pairs");
    assert_eq!(rows.len(), 24, "all pinned scenarios must be replayed");
    for (input, expected) in rows {
        let actual = match *input.as_slice() {
            [0, stage, binding, now, until, lease] => reference(stage, binding, now, until, lease),
            [1, transferred, now, expiry] => acknowledge(transferred, now, expiry),
            [2, prior, increment] => observed(prior, increment),
            [3, left, right, rate] => priced(left, right, rate),
            [4, total, read, write] => inclusive(total, read, write),
            _ => panic!("unrecognized Bend 2 scenario: {input:?}"),
        };
        assert_eq!(actual, expected, "Bend 2 scenario {input:?}");
    }
}
