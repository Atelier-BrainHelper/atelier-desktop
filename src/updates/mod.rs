//! The updater (ADR 0038 in the docs repository): checks for a newer
//! version, downloads it, checks it, and installs it when the app quits.
//!
//! - [`feed`]: the signed list of the newest version, per channel;
//! - [`signature`]: the minisign signatures and the keys the app trusts;
//! - [`install`]: the update put in place of the app when it quits.
//!
//! It runs only in official builds (`startup::OFFICIAL_BUILD`, ADR 0039).
//! Its work runs on background threads; views only read its state and ask
//! it to act, and never touch the network themselves.

pub mod feed;
pub mod install;
pub mod signature;
