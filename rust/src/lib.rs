//! Core types for the player-side manager.
//!
//! The point of this crate is to make the dangerous invariants unrepresentable
//! rather than documented: a target identity cannot be invented, a journal phase
//! cannot be a free-form string, and a baseline cannot exist with a malformed
//! digest. See `docs/PORT_SPEC.md` for the behaviour these types encode.

pub mod addons;
pub mod apply;
pub mod baseline;
pub mod bundle;
pub mod claims;
pub mod deploy;
pub mod diagnose;
pub mod emip;
pub mod health;
pub mod import;
pub mod install_detect;
pub mod journal;
pub mod jobs;
pub mod library;
pub mod meta;
pub mod preflight;
pub mod prepare;
pub mod provider;
pub mod receipt;
pub mod recovery;
pub mod safety;
pub mod scope;
pub mod target;
pub mod ui_api;
pub mod ui_bridge;
pub mod unity_assets;
