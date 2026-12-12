use windows::Win32::Foundation::NO_ERROR;
use windows::Win32::NetworkManagement::IpHelper::{
    ConvertInterfaceGuidToLuid, GetIfEntry2, MIB_IF_ROW2,
};
use windows::Win32::NetworkManagement::Ndis::NET_LUID_LH;
use windows::core::GUID;

/// Cumulative traffic counters for one network interface.
///
/// The values are absolute since the interface was last reset; the UI derives
/// the current rate from two consecutive samples.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AdapterStats {
    pub received_bytes: u64,
    pub sent_bytes: u64,
    pub received_packets: u64,
    pub sent_packets: u64,
    pub received_errors: u64,
    pub sent_errors: u64,
    pub received_discards: u64,
    pub sent_discards: u64,
}

/// Reads the cumulative counters for the interface identified by `guid`.
///
/// Uses the IP Helper API (`GetIfEntry2`), which reads the 64-bit counters
/// straight from the kernel. It does not create a COM/WMI session, so it is
/// cheap enough to call once per second.
pub fn read_stats(guid: &str) -> Result<AdapterStats, String> {
    let parsed =
        parse_guid(guid).ok_or_else(|| format!("Invalid adapter GUID: {guid}"))?;

    let mut luid = NET_LUID_LH::default();
    let status = unsafe { ConvertInterfaceGuidToLuid(&parsed, &mut luid) };

    if status != NO_ERROR {
        return Err(format!(
            "ConvertInterfaceGuidToLuid failed for {guid}: {status}"
        ));
    }

    let mut row = MIB_IF_ROW2 {
        InterfaceLuid: luid,
        ..Default::default()
    };

    let status = unsafe { GetIfEntry2(&mut row) };

    if status != NO_ERROR {
        return Err(format!("GetIfEntry2 failed for {guid}: {status}"));
    }

    Ok(AdapterStats {
        received_bytes: row.InOctets,
        sent_bytes: row.OutOctets,
        received_packets: row.InUcastPkts.saturating_add(row.InNUcastPkts),
        sent_packets: row.OutUcastPkts.saturating_add(row.OutNUcastPkts),
        received_errors: row.InErrors,
        sent_errors: row.OutErrors,
        received_discards: row.InDiscards,
        sent_discards: row.OutDiscards,
    })
}

/// Parses a canonical GUID string (with or without braces and dashes) into a
/// `GUID`.
fn parse_guid(value: &str) -> Option<GUID> {
    let digits: String = value.chars().filter(|c| c.is_ascii_hexdigit()).collect();

    if digits.len() != 32 {
        return None;
    }

    u128::from_str_radix(&digits, 16)
        .ok()
        .map(GUID::from_u128)
}

#[cfg(test)]
mod tests {
    use super::parse_guid;

    #[test]
    fn parses_canonical_and_braced_guids() {
        let plain = parse_guid("A1B2C3D4-E5F6-7890-ABCD-EF0123456789").unwrap();
        let braced = parse_guid("{a1b2c3d4-e5f6-7890-abcd-ef0123456789}").unwrap();

        assert_eq!(plain, braced);
        assert_eq!(plain.to_u128(), 0xA1B2C3D4E5F67890ABCDEF0123456789);
    }

    #[test]
    fn rejects_malformed_guids() {
        assert!(parse_guid("").is_none());
        assert!(parse_guid("not-a-guid").is_none());
        assert!(parse_guid("A1B2C3D4").is_none());
    }
}
