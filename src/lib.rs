//! Core library for **MyPassKey**, an app-bound encrypted desktop password manager.
//!
//! Exposes the cryptographic engine, vault data models, portable/custom storage layer,
//! browser launcher, and password generator as a clean, testable library crate.

#![forbid(unsafe_code)]

pub mod breach;
pub mod browser;
pub mod crypto;
pub mod model;
pub mod password_gen;
pub mod storage;
mod wordlist;

/// Developer / copyright attribution constants.
pub const APP_AUTHOR: &str = "Udavin Wijesundara";
pub const APP_COPYRIGHT_NOTICE: &str = "© 2026 Developed by Udavin Wijesundara";
pub const APP_WEBSITE_DISPLAY: &str = "udavinwijesundara.com";
pub const APP_WEBSITE_URL: &str = "https://udavinwijesundara.com";
