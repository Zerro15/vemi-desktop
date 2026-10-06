//! Vemi domain foundations. Adapted from Grigory's M0; no filesystem/network I/O.
pub mod clock;
pub mod error;
pub mod id;
pub mod model;
pub mod ports;
pub mod rules;
#[cfg(any(test, feature = "testkit"))]
pub mod testkit;
pub mod timeparse;
