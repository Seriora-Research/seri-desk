//! Plugins, MCP clients, skills, rules, memory, and hooks for Seri.

pub mod error;
pub mod injection_scan;

pub use error::ExtensionError;
pub use injection_scan::{scan_for_injection, InjectionCategory, InjectionHit};
