//! Sieve 64 backend library crate.
//!
//! Holds the core logic so it can be unit-tested without booting the HTTP server.
//! `main.rs` is a thin binary layered on top of this crate.

pub mod analysis;
pub mod chess_engine;
pub mod config;
pub mod llm;
pub mod notation;
