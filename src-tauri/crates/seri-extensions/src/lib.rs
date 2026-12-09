//! Plugins, MCP clients, skills, rules, memory, and hooks for Seri.

pub mod error;
pub mod injection_scan;
pub mod review;

pub use error::ExtensionError;
pub use injection_scan::{scan_for_injection, InjectionCategory, InjectionHit};
pub use review::{
    approve_proposal, hash_file_on_disk, list_pending_views, normalize_lf, read_file_normalized,
    reject_proposal, sha256_hex, ReviewInbox, ReviewProposalView,
};
