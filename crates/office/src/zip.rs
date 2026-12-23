//! A zip file as office programs read them.

/// The first part of every file: it names the program that made it, and is stored as it is ([`crate::made_here`]).
pub const FIRST: &str = "docProps/app.xml";

/// The parts as one zip file, in their order, each deflated but the first. The same parts give the same bytes: no time
/// is written.
pub fn pack(parts: &[(String, String)]) -> Vec<u8> {
    let (mut out, mut central) = (Vec::new(), Vec::new());
    for (name, text) in parts {
        let raw = text.as_bytes();
        let (method, data) = if name == FIRST {
            (0u16, raw.to_vec())
        } else {
            (8u16, miniz_oxide::deflate::compress_to_vec(raw, 6))
        };
        // What the part's own header and the list at the end both say of it. The date is the first a zip can hold.
        let mut about = Vec::new();
        about.extend(20u16.to_le_bytes());
        about.extend(0x0800u16.to_le_bytes());
        about.extend(method.to_le_bytes());
        about.extend(0u16.to_le_bytes());
        about.extend(0x0021u16.to_le_bytes());
        about.extend(crc32(raw).to_le_bytes());
        about.extend((data.len() as u32).to_le_bytes());
        about.extend((raw.len() as u32).to_le_bytes());
        about.extend((name.len() as u16).to_le_bytes());
        about.extend(0u16.to_le_bytes());

        central.extend(0x0201_4b50u32.to_le_bytes());
        central.extend(20u16.to_le_bytes());
        central.extend(&about);
        // The comment's length, the disk, the inner and the outer attributes: none.
        central.extend([0u8; 10]);
        central.extend((out.len() as u32).to_le_bytes());
        central.extend(name.as_bytes());

        out.extend(0x0403_4b50u32.to_le_bytes());
        out.extend(&about);
        out.extend(name.as_bytes());
        out.extend(data);
    }
    let at = out.len() as u32;
    let size = central.len() as u32;
    let count = parts.len() as u16;
    out.extend(central);
    out.extend(0x0605_4b50u32.to_le_bytes());
    out.extend([0u8; 4]);
    out.extend(count.to_le_bytes());
    out.extend(count.to_le_bytes());
    out.extend(size.to_le_bytes());
    out.extend(at.to_le_bytes());
    out.extend(0u16.to_le_bytes());
    out
}

/// The check sum a zip keeps of each part (CRC-32, IEEE 802.3).
fn crc32(bytes: &[u8]) -> u32 {
    let table: [u32; 256] = std::array::from_fn(|n| {
        (0..8).fold(n as u32, |c, _| {
            if c & 1 == 1 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            }
        })
    });
    !bytes.iter().fold(!0u32, |c, b| {
        table[((c ^ u32::from(*b)) & 0xFF) as usize] ^ (c >> 8)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_check_sum_is_the_one_every_program_uses() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
    }
}
