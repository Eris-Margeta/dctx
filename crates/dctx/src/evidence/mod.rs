// SPDX-License-Identifier: Apache-2.0
//! Verified source evidence. The caller owns the source, authority and lifetime.
//! A successful packet covers every required predicate over its stated input projection.
//! Existing ranked context and RPC transports remain independent.

mod adapters;
mod application;
mod domain;
mod ports;

pub use adapters::managed::ManagedFacts;
pub use application::{Channel, EvidenceSession, Reply, Statistics, Stream};
pub use application::{FunctionFinder, FunctionMatch, FunctionScan, FunctionSource, find_function};
pub use domain::accounting;
pub use domain::delivery;
pub use domain::{
    Claim, Delivery, FILE_LIMIT, FRAME_LIMIT, Limits, Mode, PacketRequest, Reason, SourceSelector,
    planner,
};
pub use ports::EvidenceSource;
