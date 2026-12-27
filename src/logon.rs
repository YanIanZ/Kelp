//! Legacy client initialization using an explicitly supplied local item catalog.
use std::{
    fs::File,
    io::{self, Read},
    path::Path,
};

pub(crate) fn catalog_checksum(path: &Path) -> io::Result<u32> {
    let file = File::open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || !(6..=16 * 1024 * 1024).contains(&metadata.len()) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid QA catalog",
        ));
    }
    let mut catalog = Vec::new();
    file.take(16 * 1024 * 1024 + 1).read_to_end(&mut catalog)?;
    if catalog.len() as u64 != metadata.len() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "QA catalog changed during read",
        ));
    }
    Ok(catalog.iter().fold(0x5555_5555_u32, |sum, byte| {
        sum.rotate_left(5).wrapping_add(u32::from(*byte))
    }))
}

pub(crate) fn acceptance(protocol: u32, catalog: u32) -> Vec<u8> {
    let properties = format!("proto={protocol}|server_tick=0|game_theme=growtopia");
    let mut packet = vec![0; 61];
    packet[0] = 4;
    packet[4] = 1;
    packet[8..12].copy_from_slice(&(-1i32).to_le_bytes());
    packet[16] = 8;
    packet[60] = 6;
    for (index, value) in [
        "OnSuperMainStartAcceptLogonHrdxs47254722215a",
        "",
        "ubistatic-a.akamaihd.net",
        "cache/",
        "",
        &properties,
    ]
    .into_iter()
    .enumerate()
    {
        packet.push(index as u8);
        if index == 1 {
            packet.push(5);
            packet.extend_from_slice(&catalog.to_le_bytes());
        } else {
            packet.push(2);
            packet.extend_from_slice(&(value.len() as u32).to_le_bytes());
            packet.extend_from_slice(value.as_bytes());
        }
    }
    let length = (packet.len() - 60) as u32;
    packet[56..60].copy_from_slice(&length.to_le_bytes());
    packet
}

#[cfg(test)]
mod tests {
    #[test]
    fn acceptance_packet_fits_ipc_and_uses_variant_contract() {
        let response = super::acceptance(230, 0x12345678);
        assert!(response.len() <= 255);
        assert_eq!(&response[..5], &[4, 0, 0, 0, 1]);
        assert_eq!(
            u32::from_le_bytes(response[56..60].try_into().unwrap()) as usize,
            response.len() - 60
        );
        assert_eq!(response[60], 6);
        let first = b"OnSuperMainStartAcceptLogonHrdxs47254722215a";
        assert_eq!(&response[67..67 + first.len()], first);
        assert_eq!(
            &response[67 + first.len()..73 + first.len()],
            &[1, 5, 0x78, 0x56, 0x34, 0x12]
        );
    }
}
