//! Shared OpenPGP armor handling for package-signature adapters.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;

pub const KEY_ARMOR_BEGIN: &str = "-----BEGIN PGP PUBLIC KEY BLOCK-----";
pub const KEY_ARMOR_END: &str = "-----END PGP PUBLIC KEY BLOCK-----";

pub fn dearmor_public_key(armored: &str) -> Result<Vec<u8>, String> {
    let start = armored
        .find(KEY_ARMOR_BEGIN)
        .ok_or_else(|| "the signing key is not armored".to_owned())?;
    let end = armored[start..]
        .find(KEY_ARMOR_END)
        .map(|offset| start + offset)
        .ok_or_else(|| "the signing key armor is truncated".to_owned())?;
    let body = &armored[start + KEY_ARMOR_BEGIN.len()..end];
    let mut payload = String::new();
    let mut crc: Option<String> = None;
    for (index, line) in body.lines().enumerate() {
        let line = line.trim();
        if index == 0 || line.is_empty() || line.contains(':') && payload.is_empty() {
            continue;
        }
        if let Some(checksum) = line.strip_prefix('=') {
            crc = Some(checksum.to_owned());
            break;
        }
        if line.chars().all(|ch| ch.is_ascii_hexdigit()) && line.len() == 4 && payload.len() % 4 == 2 {
            crc = Some(line.to_owned());
            break;
        }
        payload.push_str(line);
    }
    let bytes = STANDARD
        .decode(payload.as_bytes())
        .map_err(|_| "the signing key armor is not base64".to_owned())?;
    if bytes.is_empty() || bytes[0] & 0x80 == 0 {
        return Err("the signing key is not an OpenPGP packet".to_owned());
    }
    if let Some(expected) = crc
        && let Ok(expected) = STANDARD.decode(expected.as_bytes())
        && expected.len() == 3
    {
        let expected = u32::from_be_bytes([0, expected[0], expected[1], expected[2]]);
        if crc24(&bytes) != expected {
            return Err("the signing key checksum is invalid".to_owned());
        }
    }
    Ok(bytes)
}

fn crc24(bytes: &[u8]) -> u32 {
    let mut crc = 0xB7_04_CE_u32;
    for byte in bytes {
        crc ^= u32::from(*byte) << 16;
        for _ in 0..8 {
            crc <<= 1;
            if crc & 0x100_0000 != 0 {
                crc ^= 0x0186_4CFB_u32;
            }
        }
    }
    crc & 0xFF_FFFF
}
