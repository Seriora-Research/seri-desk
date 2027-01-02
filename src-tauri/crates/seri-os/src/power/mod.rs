pub mod wol;

use crate::types::PowerStatus;

pub use wol::{build_wol_magic_packet, parse_mac_address, send_wol_magic_packet};

/// Best-effort portable AC / battery status probe (no elevated OS permissions required).
pub fn read_power_status() -> PowerStatus {
    PowerStatus::default()
}
