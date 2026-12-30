// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali

use crate::evidence::domain::delivery::*;
use std::cell::Cell;

const A: &str =
    "chunk:v1:sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa:1";
const B: &str =
    "chunk:v1:sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb:2";
const C: &str =
    "chunk:v1:sha256:cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc:0";

struct ExactVerifier<'a> {
    grant: &'a ReceiverGrant,
    expires_at: Cell<Option<u64>>,
    calls: Cell<usize>,
}

impl LeaseVerifier for ExactVerifier<'_> {
    fn verify(&self, check: &ReferenceCheck<'_>) -> Option<u64> {
        self.calls.set(self.calls.get() + 1);
        if check.grant != self.grant
            || check.payload_id != A
            || check.mode != ReferenceMode::Reconstructible
        {
            return None;
        }
        self.expires_at.get()
    }
}

#[test]
fn separate_preparation_transfer_acceptance_and_live_reconstruction() {
    let mut ledger = ReceiverLedger::new(1).unwrap();
    let grant = ledger.register("r1", "scope").unwrap();
    let verifier = ExactVerifier {
        grant: &grant,
        expires_at: Cell::new(Some(10)),
        calls: Cell::new(0),
    };
    let offer = ledger.prepare_offer(&grant, &[A, B], 1, 8).unwrap();
    let (incarnation, sequence) = offer.parts();
    assert_eq!(
        ledger.resolve_offer(&grant, incarnation, sequence, 1),
        Err(DeliveryError::Stale)
    );
    assert_eq!(
        ledger.ack(&grant, offer, &[A], 1),
        Err(DeliveryError::Stale)
    );

    ledger.commit_offer(&grant, offer, 1).unwrap();
    assert_eq!(
        ledger.resolve_offer(&grant, incarnation, sequence, 1),
        Ok(offer)
    );
    assert_eq!(
        ledger.can_reference(&grant, A, ReferenceMode::Reconstructible, 1, 3, &verifier),
        Ok(false)
    );
    assert_eq!(verifier.calls.get(), 0);

    assert_eq!(
        ledger.ack(&grant, offer, &[A, A], 1),
        Err(DeliveryError::Invalid)
    );
    assert_eq!(
        ledger.ack(&grant, offer, &[C], 1),
        Err(DeliveryError::Unoffered)
    );
    assert_eq!(ledger.ack(&grant, offer, &[A], 1), Ok(AckStatus::Recorded));
    assert_eq!(ledger.ack(&grant, offer, &[A], 1), Ok(AckStatus::Duplicate));
    assert_eq!(
        ledger.ack(&grant, offer, &[B], 1),
        Err(DeliveryError::Conflict)
    );
    assert_eq!(
        ledger.can_reference(&grant, B, ReferenceMode::Reconstructible, 1, 3, &verifier),
        Ok(false)
    );
    assert_eq!(verifier.calls.get(), 0);

    assert_eq!(
        ledger.can_reference(&grant, A, ReferenceMode::ActiveContext, 1, 3, &verifier),
        Ok(false)
    );
    assert_eq!(
        ledger.can_reference(&grant, A, ReferenceMode::Reconstructible, 1, 10, &verifier),
        Ok(true)
    );
    assert_eq!(
        ledger.can_reference(&grant, A, ReferenceMode::Reconstructible, 1, 11, &verifier),
        Ok(false)
    );
    verifier.expires_at.set(None);
    assert_eq!(
        ledger.can_reference(&grant, A, ReferenceMode::Reconstructible, 2, 3, &verifier),
        Ok(false)
    );
    assert_eq!(verifier.calls.get(), 4);
}

#[test]
fn reset_foreign_scope_and_fresh_incarnation_never_share_delivery() {
    let mut ledger = ReceiverLedger::new(1).unwrap();
    let grant = ledger.register("r1", "scope").unwrap();
    let other = ledger.register("r2", "other").unwrap();
    let offer = ledger.offer(&grant, &[A, B], 1, 5).unwrap();
    assert_eq!(
        ledger.ack(&other, offer, &[A], 1),
        Err(DeliveryError::Stale)
    );
    assert_eq!(
        ledger.ack(&grant, offer, &[A, B], 1),
        Ok(AckStatus::Recorded)
    );
    assert_eq!(
        ledger.ack(&grant, offer, &[B, A], 1),
        Ok(AckStatus::Duplicate)
    );
    let next = ledger.reset(&grant, 2).unwrap();
    assert_eq!(next.epoch(), 1);
    assert!(matches!(ledger.reset(&grant, 2), Err(DeliveryError::Stale)));
    assert_eq!(
        ledger.ack(&next, offer, &[A, B], 2),
        Err(DeliveryError::Stale)
    );
    let verifier = ExactVerifier {
        grant: &next,
        expires_at: Cell::new(Some(10)),
        calls: Cell::new(0),
    };
    assert_eq!(
        ledger.can_reference(&next, A, ReferenceMode::Reconstructible, 2, 3, &verifier),
        Ok(false)
    );

    let mut reopened = ReceiverLedger::new(2).unwrap();
    let fresh = reopened.register("r1", "scope").unwrap();
    let fresh_offer = reopened.offer(&fresh, &[A], 2, 5).unwrap();
    assert_ne!(fresh_offer, offer);
    assert_eq!(
        reopened.ack(&next, fresh_offer, &[A], 2),
        Err(DeliveryError::Stale)
    );
    assert_eq!(
        reopened.ack(&fresh, offer, &[A], 2),
        Err(DeliveryError::Stale)
    );
}

#[test]
fn expired_or_failed_offers_do_not_establish_acceptance() {
    let mut ledger = ReceiverLedger::new(1).unwrap();
    let grant = ledger.register("r1", "scope").unwrap();
    let cancelled = ledger.prepare_offer(&grant, &[A], 1, 3).unwrap();
    ledger.cancel_offer(&grant, cancelled, 1).unwrap();
    assert_eq!(
        ledger.commit_offer(&grant, cancelled, 1),
        Err(DeliveryError::Stale)
    );
    let lost = ledger.offer(&grant, &[A], 1, 3).unwrap();
    assert_ne!(lost, cancelled);
    assert_eq!(ledger.ack(&grant, lost, &[A], 3), Err(DeliveryError::Stale));
    assert_eq!(
        ledger.offer(&grant, &[A], 3, 300_004),
        Err(DeliveryError::Invalid)
    );
    let live = ledger.offer(&grant, &[A], 3, 4).unwrap();
    assert_eq!(ledger.ack(&grant, live, &[A], 3), Ok(AckStatus::Recorded));
    assert_eq!(ledger.ack(&grant, live, &[A], 4), Err(DeliveryError::Stale));
    let verifier = ExactVerifier {
        grant: &grant,
        expires_at: Cell::new(Some(4)),
        calls: Cell::new(0),
    };
    assert_eq!(
        ledger.can_reference(&grant, A, ReferenceMode::Reconstructible, 4, 5, &verifier),
        Ok(false)
    );
}

#[test]
fn clock_regression_invalidates_the_incarnation() {
    let mut ledger = ReceiverLedger::new(1).unwrap();
    let grant = ledger.register("r1", "scope").unwrap();
    let offer = ledger.offer(&grant, &[A], 2, 5).unwrap();
    ledger.ack(&grant, offer, &[A], 2).unwrap();
    let verifier = ExactVerifier {
        grant: &grant,
        expires_at: Cell::new(Some(10)),
        calls: Cell::new(0),
    };
    assert_eq!(
        ledger.can_reference(&grant, A, ReferenceMode::Reconstructible, 1, 3, &verifier),
        Err(DeliveryError::ClockRegression)
    );
    assert_eq!(
        ledger.can_reference(&grant, A, ReferenceMode::Reconstructible, 3, 4, &verifier),
        Err(DeliveryError::ClockRegression)
    );
    assert_eq!(verifier.calls.get(), 0);
}

#[test]
fn caps_bound_each_receiver_and_total_payload_storage() {
    let mut ledger = ReceiverLedger::new(1).unwrap();
    let grant = ledger.register("first", "scope").unwrap();
    let other = ledger.register("second", "other").unwrap();
    let names: Vec<_> = (0..1_365)
        .map(|id| format!("chunk:v1:sha256:{id:064x}:1"))
        .collect();
    let ids: Vec<_> = names.iter().map(String::as_str).collect();
    let full = ledger.offer(&grant, &ids, 1, 2).unwrap();
    assert_eq!(ledger.offer(&other, &[A], 1, 3), Err(DeliveryError::Limit));
    assert_eq!(ledger.ack(&grant, full, &ids, 1), Ok(AckStatus::Recorded));
    for _ in 0..16 {
        ledger.offer(&other, &[A], 2, 3).unwrap();
    }
    assert_eq!(ledger.offer(&other, &[A], 2, 3), Err(DeliveryError::Limit));
    assert!(ledger.offer(&other, &[A], 3, 4).is_ok());

    for number in 2..128 {
        ledger.register(&format!("r{number}"), "scope").unwrap();
    }
    assert!(matches!(
        ledger.register("overflow", "scope"),
        Err(DeliveryError::Limit)
    ));
}

#[test]
fn admits_canonical_chunk_ids_without_widening_receiver_handles() {
    let mut ledger = ReceiverLedger::new(1).unwrap();
    assert!(matches!(
        ledger.register("receiver:other", "scope"),
        Err(DeliveryError::Invalid)
    ));
    let grant = ledger.register("receiver_1", "scope").unwrap();
    for invalid in [
        "a".to_owned(),
        A.replace(":v1:", ":v2:"),
        A.replace(":sha256:", ":SHA256:"),
        A.replacen(":aaaa", ":Aaaa", 1),
        format!("{A}:"),
        format!("{}01", &A[..A.len() - 1]),
        format!("{}18446744073709551616", &A[..A.len() - 1]),
    ] {
        assert_eq!(
            ledger.prepare_offer(&grant, &[&invalid], 1, 2),
            Err(DeliveryError::Invalid),
            "{invalid}"
        );
    }
    let offer = ledger.offer(&grant, &[A, B, C], 1, 2).unwrap();
    assert_eq!(
        ledger.ack(&grant, offer, &[B, C], 1),
        Ok(AckStatus::Recorded)
    );
    assert_eq!(
        ledger.ack(&grant, offer, &[C, B], 1),
        Ok(AckStatus::Duplicate)
    );
}
