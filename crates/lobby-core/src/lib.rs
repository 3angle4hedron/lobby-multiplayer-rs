//! lobby-core — the Rust rebuild of `lobby-multiplayer` (skills/lobby-multiplayer/scripts/lobby.py).
//!
//! Ported so far: the pure task rules (touch normalisation, overlap, junk filter, cover, conflict).
//! Parity is the spec: `golden/tasks_vectors.json`, captured from the Python at `lobby_sha`
//! by `golden/gen_tasks_vectors.py`; `cargo test` must reproduce every vector exactly.

pub mod app;
pub mod config;
pub mod gitstate;
pub mod policy;
pub mod proc;
pub mod profile;
pub mod scope;
pub mod store;
pub mod tasks;

pub use app::App;
pub use config::Config;
pub use store::{tail_chars, truncate_chars};
