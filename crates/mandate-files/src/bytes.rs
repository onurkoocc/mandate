use crate::FileFault;

pub(crate) fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    let end = at.checked_add(2)?;
    Some(u16::from_le_bytes(bytes.get(at..end)?.try_into().ok()?))
}

pub(crate) fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    let end = at.checked_add(4)?;
    Some(u32::from_le_bytes(bytes.get(at..end)?.try_into().ok()?))
}

pub(crate) fn find(bytes: &[u8], what: &[u8], from: usize) -> Option<usize> {
    bytes
        .get(from..)?
        .windows(what.len())
        .position(|window| window == what)
        .map(|at| at.saturating_add(from))
}

/// The text of a file: UTF-8, or UTF-16 when a byte order mark says so.
pub(crate) fn decode(bytes: &[u8]) -> Result<String, FileFault> {
    let wide = |rest: &[u8], read: fn([u8; 2]) -> u16| {
        let (pairs, odd) = rest.as_chunks::<2>();
        let units = pairs.iter().map(|pair| read(*pair));
        let text = char::decode_utf16(units).collect::<Result<String, _>>();
        text.ok().filter(|_| odd.is_empty())
    };
    let text = if let Some(rest) = bytes.strip_prefix(&[0xff, 0xfe]) {
        wide(rest, u16::from_le_bytes)
    } else if let Some(rest) = bytes.strip_prefix(&[0xfe, 0xff]) {
        wide(rest, u16::from_be_bytes)
    } else {
        let rest = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes);
        std::str::from_utf8(rest).ok().map(str::to_owned)
    };
    let text = text.ok_or_else(|| {
        FileFault::new(
            "not_utf8",
            "the text is not UTF-8; save it as \"CSV UTF-8\" or as Unicode text",
        )
    })?;
    if text.contains('\0') {
        return Err(FileFault::new("text_nul", "the text holds a NUL character"));
    }
    Ok(text)
}

/// The CRC-32 of ZIP.
pub(crate) fn crc32(bytes: &[u8]) -> u32 {
    let table: [u32; 256] = std::array::from_fn(|n| {
        let mut c = u32::try_from(n).unwrap_or(0);
        for _ in 0..8 {
            c = if c & 1 == 1 {
                0xedb8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
        }
        c
    });
    let mut crc = u32::MAX;
    for byte in bytes {
        let low = usize::from(crc.to_le_bytes().first().copied().unwrap_or(0) ^ byte);
        crc = table.get(low).copied().unwrap_or(0) ^ (crc >> 8);
    }
    !crc
}

/// The Adler-32 of zlib.
pub(crate) fn adler32(bytes: &[u8]) -> u32 {
    let (mut a, mut b) = (1_u32, 0_u32);
    for byte in bytes {
        a = a.wrapping_add(u32::from(*byte)) % 65_521;
        b = b.wrapping_add(a) % 65_521;
    }
    (b << 16) | a
}
