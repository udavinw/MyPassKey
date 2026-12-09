//! Core library for **RustVault**, an app-bound encrypted desktop password manager.
//!
//! Exposes the cryptographic engine, vault data models, portable/custom storage layer,
//! browser launcher, and password generator as a clean, testable library crate.

pub mod browser;
pub mod crypto;
pub mod model;
pub mod password_gen;
pub mod storage;
