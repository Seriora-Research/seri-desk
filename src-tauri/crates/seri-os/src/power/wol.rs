use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};

use crate::error::OsError;
use crate::types::WolResult;

pub const WOL_MAGIC_PACKET_LEN: usize = 6 + 16 * 6;
pub const DEFAULT_WOL_PORT: u16 = 9;

/// Parses a MAC address in `AA:BB:CC:DD:EE:FF` or `AA-BB-CC-DD-EE-FF` form.
pub fn parse_mac_address(raw: &str) -> Result<[u8; 6], OsError> {
    let trimmed = raw.trim();
    let sep = if trimmed.contains(':') {
        ':'
    } else if trimmed.contains('-') {
        '-'
    } else {
        return Err(OsError::InvalidMac(
            "Expected 6 hex octets separated by ':' or '-'.".to_string(),
        ));
    };

    let parts: Vec<&str> = trimmed.split(sep).collect();
    if parts.len() != 6 {
        return Err(OsError::InvalidMac(format!(
            "Expected 6 MAC octets, got {}.",
            parts.len()
        )));
    }

    let mut mac = [0u8; 6];
    for (idx, part) in parts.iter().enumerate() {
        if part.len() != 2 {
            return Err(OsError::InvalidMac(format!(
                "Invalid MAC octet '{part}' (must be 2 hex digits)."
            )));
        }
        mac[idx] = u8::from_str_radix(part, 16)
            .map_err(|_| OsError::InvalidMac(format!("Non-hex MAC octet '{part}'.")))?;
    }
    Ok(mac)
}

/// Builds a standard 102-byte Wake-on-LAN magic packet: 6x `0xFF` followed by 16x MAC.
pub fn build_wol_magic_packet(mac: [u8; 6]) -> [u8; WOL_MAGIC_PACKET_LEN] {
    let mut packet = [0u8; WOL_MAGIC_PACKET_LEN];
    packet[..6].fill(0xFF);
    for i in 0..16 {
        let offset = 6 + i * 6;
        packet[offset..offset + 6].copy_from_slice(&mac);
    }
    packet
}

/// Sends an opt-in LAN UDP Wake-on-LAN magic packet to `broadcast_addr` (default `255.255.255.255:9`).
pub fn send_wol_magic_packet(
    mac_address: &str,
    broadcast_addr: Option<&str>,
) -> Result<WolResult, OsError> {
    let mac = parse_mac_address(mac_address)?;
    let packet = build_wol_magic_packet(mac);
    let target_ip = match broadcast_addr.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => raw.parse::<Ipv4Addr>().map_err(|_| {
            OsError::Wol(format!(
                "Broadcast address '{raw}' must be a valid IPv4 address."
            ))
        })?,
        None => Ipv4Addr::BROADCAST,
    };
    let target = SocketAddrV4::new(target_ip, DEFAULT_WOL_PORT);

    let socket = UdpSocket::bind(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0))
        .map_err(|err| OsError::Wol(format!("Failed binding UDP socket: {err}")))?;
    socket
        .set_broadcast(true)
        .map_err(|err| OsError::Wol(format!("Failed enabling UDP broadcast: {err}")))?;
    let bytes_sent = socket
        .send_to(&packet, target)
        .map_err(|err| OsError::Wol(format!("Failed sending WoL magic packet: {err}")))?;

    let normalized_mac = format!(
        "{:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}",
        mac[0], mac[1], mac[2], mac[3], mac[4], mac[5]
    );
    Ok(WolResult {
        mac_address: normalized_mac,
        broadcast_addr: target.to_string(),
        bytes_sent: bytes_sent as u32,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_colon_and_hyphen_macs_and_builds_102_byte_magic_packet() {
        let mac1 = parse_mac_address("aa:bb:cc:dd:ee:ff").unwrap();
        let mac2 = parse_mac_address("AA-BB-CC-DD-EE-FF").unwrap();
        assert_eq!(mac1, [0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0xFF]);
        assert_eq!(mac1, mac2);

        let pkt = build_wol_magic_packet(mac1);
        assert_eq!(pkt.len(), 102);
        assert_eq!(&pkt[..6], &[0xFF; 6]);
        for i in 0..16 {
            assert_eq!(&pkt[6 + i * 6..6 + (i + 1) * 6], &mac1);
        }
    }

    #[test]
    fn rejects_malformed_mac_addresses() {
        assert!(parse_mac_address("not-a-mac").is_err());
        assert!(parse_mac_address("AA:BB:CC:DD:EE").is_err());
        assert!(parse_mac_address("ZZ:BB:CC:DD:EE:FF").is_err());
    }
}
