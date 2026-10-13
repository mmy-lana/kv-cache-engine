//! kv-cache-engine library crate — exposes engine, DTOs, API router, and state
//! for integration tests and the binary target.

pub mod api;
pub mod dto;
pub mod engine;
pub mod error;
pub mod meta;
pub mod snapshot;
pub mod state;
pub mod sweeper;
