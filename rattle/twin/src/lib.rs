//! Pure-Rust twin of the Rattle task-rule core in `../core/src/main.rt`.
//!
//! The decisions live in `crates/lobby-core/src/tasks.rs` (the repo's Rust
//! implementation); the `TOUCH1` framing lives in `crates/lobby-core/src/policy.rs`.
//! This crate is the standalone twin binary the differential sweep spawns, so it
//! cannot drift from the Rust implementation the repo actually calls.

pub mod policy;

pub use policy::{respond_bytes, MAX_INPUT};
