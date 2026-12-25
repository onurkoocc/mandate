//! DEFLATE (RFC 1951), with a bound on what comes out.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Broken {
    Damaged,
    TooLarge,
}

struct Bits<'a> {
    bytes: &'a [u8],
    at: usize,
    hold: u32,
    count: u32,
}

impl Bits<'_> {
    fn take(&mut self, n: u32) -> Result<u32, Broken> {
        while self.count < n {
            let byte = *self.bytes.get(self.at).ok_or(Broken::Damaged)?;
            self.at = self.at.saturating_add(1);
            self.hold |= u32::from(byte).wrapping_shl(self.count);
            self.count = self.count.saturating_add(8);
        }
        let mask = 1_u32.wrapping_shl(n).wrapping_sub(1);
        let value = self.hold & mask;
        self.hold = self.hold.wrapping_shr(n);
        self.count = self.count.saturating_sub(n);
        Ok(value)
    }

    fn whole_byte(&mut self) {
        self.hold = 0;
        self.count = 0;
    }
}

struct Codes {
    counts: [u32; 16],
    symbols: Vec<u16>,
}

impl Codes {
    fn new(lengths: &[u8], may_be_partial: bool) -> Result<Codes, Broken> {
        let mut counts = [0_u32; 16];
        for length in lengths.iter().filter(|length| **length > 0) {
            let count = counts
                .get_mut(usize::from(*length))
                .ok_or(Broken::Damaged)?;
            *count = count.saturating_add(1);
        }
        let mut free = 1_i64;
        for count in counts.iter().skip(1) {
            free = free.saturating_mul(2).saturating_sub(i64::from(*count));
            if free < 0 {
                return Err(Broken::Damaged);
            }
        }
        let used: u32 = counts.iter().sum();
        if free > 0 && !(may_be_partial && used <= 1) {
            return Err(Broken::Damaged);
        }
        let mut order: Vec<(u8, u16)> = lengths
            .iter()
            .zip(0_u16..)
            .filter(|(length, _)| **length > 0)
            .map(|(length, symbol)| (*length, symbol))
            .collect();
        order.sort_unstable();
        let symbols = order.into_iter().map(|(_, symbol)| symbol).collect();
        Ok(Codes { counts, symbols })
    }

    fn read(&self, bits: &mut Bits<'_>) -> Result<u16, Broken> {
        let (mut code, mut first, mut index) = (0_u32, 0_u32, 0_u32);
        for count in self.counts.iter().skip(1) {
            code |= bits.take(1)?;
            let place = code.wrapping_sub(first);
            if code >= first && place < *count {
                let at = usize::try_from(index.wrapping_add(place)).unwrap_or(usize::MAX);
                return self.symbols.get(at).copied().ok_or(Broken::Damaged);
            }
            index = index.wrapping_add(*count);
            first = first.wrapping_add(*count).wrapping_shl(1);
            code = code.wrapping_shl(1);
        }
        Err(Broken::Damaged)
    }
}

const LENGTHS: [(u16, u8); 29] = [
    (3, 0),
    (4, 0),
    (5, 0),
    (6, 0),
    (7, 0),
    (8, 0),
    (9, 0),
    (10, 0),
    (11, 1),
    (13, 1),
    (15, 1),
    (17, 1),
    (19, 2),
    (23, 2),
    (27, 2),
    (31, 2),
    (35, 3),
    (43, 3),
    (51, 3),
    (59, 3),
    (67, 4),
    (83, 4),
    (99, 4),
    (115, 4),
    (131, 5),
    (163, 5),
    (195, 5),
    (227, 5),
    (258, 0),
];
const DISTANCES: [(u16, u8); 30] = [
    (1, 0),
    (2, 0),
    (3, 0),
    (4, 0),
    (5, 1),
    (7, 1),
    (9, 2),
    (13, 2),
    (17, 3),
    (25, 3),
    (33, 4),
    (49, 4),
    (65, 5),
    (97, 5),
    (129, 6),
    (193, 6),
    (257, 7),
    (385, 7),
    (513, 8),
    (769, 8),
    (1025, 9),
    (1537, 9),
    (2049, 10),
    (3073, 10),
    (4097, 11),
    (6145, 11),
    (8193, 12),
    (12289, 12),
    (16385, 13),
    (24577, 13),
];
const ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

fn extended(bits: &mut Bits<'_>, table: &[(u16, u8)], symbol: u16) -> Result<usize, Broken> {
    let (base, extra) = table.get(usize::from(symbol)).ok_or(Broken::Damaged)?;
    let more = bits.take(u32::from(*extra))?;
    let value = u32::from(*base).wrapping_add(more);
    usize::try_from(value).map_err(|_| Broken::Damaged)
}

fn fixed() -> Result<(Codes, Codes), Broken> {
    let mut lengths = vec![8_u8; 144];
    lengths.extend([9; 112]);
    lengths.extend([7; 24]);
    lengths.extend([8; 8]);
    Ok((Codes::new(&lengths, false)?, Codes::new(&[5; 32], false)?))
}

fn dynamic(bits: &mut Bits<'_>) -> Result<(Codes, Codes), Broken> {
    let size = |n: u32| usize::try_from(n).map_err(|_| Broken::Damaged);
    let literals = size(bits.take(5)?)?.saturating_add(257);
    let distances = size(bits.take(5)?)?.saturating_add(1);
    let count = size(bits.take(4)?)?.saturating_add(4);
    if literals > 286 || distances > 30 {
        return Err(Broken::Damaged);
    }
    let mut lengths = [0_u8; 19];
    for place in ORDER.iter().take(count) {
        let length = u8::try_from(bits.take(3)?).map_err(|_| Broken::Damaged)?;
        *lengths.get_mut(*place).ok_or(Broken::Damaged)? = length;
    }
    let codes = Codes::new(&lengths, false)?;
    let total = literals.saturating_add(distances);
    let mut lengths: Vec<u8> = Vec::new();
    while lengths.len() < total {
        let symbol = codes.read(bits)?;
        let (value, times) = match symbol {
            0..=15 => (u8::try_from(symbol).unwrap_or(0), 1),
            16 => {
                let last = *lengths.last().ok_or(Broken::Damaged)?;
                (last, bits.take(2)?.wrapping_add(3))
            }
            17 => (0, bits.take(3)?.wrapping_add(3)),
            _ => (0, bits.take(7)?.wrapping_add(11)),
        };
        lengths.extend(std::iter::repeat_n(value, size(times)?));
    }
    if lengths.len() != total || lengths.get(256).is_none_or(|end| *end == 0) {
        return Err(Broken::Damaged);
    }
    let (first, second) = lengths.split_at_checked(literals).ok_or(Broken::Damaged)?;
    Ok((Codes::new(first, true)?, Codes::new(second, true)?))
}

/// The unpacked bytes, at most `most`, and how many packed bytes they took.
pub(crate) fn inflate(bytes: &[u8], most: usize) -> Result<(Vec<u8>, usize), Broken> {
    let mut bits = Bits {
        bytes,
        at: 0,
        hold: 0,
        count: 0,
    };
    let mut out: Vec<u8> = Vec::new();
    loop {
        let last = bits.take(1)? == 1;
        let kind = bits.take(2)?;
        if kind == 0 {
            bits.whole_byte();
            let length = crate::bytes::u16_at(bytes, bits.at).ok_or(Broken::Damaged)?;
            let check = crate::bytes::u16_at(bytes, bits.at.saturating_add(2));
            if check != Some(!length) {
                return Err(Broken::Damaged);
            }
            let start = bits.at.saturating_add(4);
            let end = start.saturating_add(usize::from(length));
            let block = bytes.get(start..end).ok_or(Broken::Damaged)?;
            if out.len().saturating_add(block.len()) > most {
                return Err(Broken::TooLarge);
            }
            out.extend_from_slice(block);
            bits.at = end;
        } else {
            let (literals, distances) = match kind {
                1 => fixed()?,
                2 => dynamic(&mut bits)?,
                _ => return Err(Broken::Damaged),
            };
            block(&mut bits, &literals, &distances, &mut out, most)?;
        }
        if last {
            return Ok((out, bits.at));
        }
    }
}

fn block(
    bits: &mut Bits<'_>,
    literals: &Codes,
    distances: &Codes,
    out: &mut Vec<u8>,
    most: usize,
) -> Result<(), Broken> {
    loop {
        let symbol = literals.read(bits)?;
        if let Ok(byte) = u8::try_from(symbol) {
            if out.len() >= most {
                return Err(Broken::TooLarge);
            }
            out.push(byte);
            continue;
        }
        if symbol == 256 {
            return Ok(());
        }
        let length = extended(bits, &LENGTHS, symbol.wrapping_sub(257))?;
        let place = distances.read(bits)?;
        let distance = extended(bits, &DISTANCES, place)?;
        let mut from = out.len().checked_sub(distance).ok_or(Broken::Damaged)?;
        if out.len().saturating_add(length) > most {
            return Err(Broken::TooLarge);
        }
        for _ in 0..length {
            let byte = *out.get(from).ok_or(Broken::Damaged)?;
            out.push(byte);
            from = from.saturating_add(1);
        }
    }
}

/// The unpacked bytes of a zlib stream (RFC 1950), its checksum compared.
pub(crate) fn zlib(bytes: &[u8], most: usize) -> Result<Vec<u8>, Broken> {
    let (Some(first), Some(second)) = (bytes.first(), bytes.get(1)) else {
        return Err(Broken::Damaged);
    };
    let head = u16::from_be_bytes([*first, *second]);
    if first & 15 != 8 || head % 31 != 0 || second & 32 != 0 {
        return Err(Broken::Damaged);
    }
    let body = bytes.get(2..).ok_or(Broken::Damaged)?;
    let (out, used) = inflate(body, most)?;
    let sum = body
        .get(used..used.saturating_add(4))
        .and_then(|sum| <[u8; 4]>::try_from(sum).ok())
        .map(u32::from_be_bytes);
    if sum != Some(crate::bytes::adler32(&out)) {
        return Err(Broken::Damaged);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    const DYNAMIC: &str = "\
        789c75d7cb711e390c04e0fb44e1108604480ecbd13805db896d0e1bd89efec547d5e836a52ab5d00f34a1fbe79f5f7f\
        fffde7f78ffb6a9fcf76e5e7b35ffbf319579b9fefbcfaf87c8f2bfefff9bc7217e0cc427c5a414641f62cc85c05b97a\
        41f6420c669c9d2147414614e4ba0bb20139a230f784b7c45b6126983b0b73dc85f9407c14645f05f93c053960de7b41\
        3ebb2067833a980d319f59981383f229cc807a73ce82dc01246aae8d9a78bea220176a2ec6acdf3d31376ace82acc926\
        13df3069303c9997228952030527cade28de70e274a89c4b1c1d176396ff37b968e4e54b8e307d437da066837ae5b791\
        eb33efb507c97e8c0bcf976aae82ec3067291fc49ca43d8966edfc4d17343ae2a80e783322db43d2d1910035dcae3f98\
        0c720e5883df106a172a16fd409644ae43c560c6497eca8c8e49817989a9a7d91b1953e26c7882b91172506e64b2a27a\
        13e146b43b910f56215991737502cc86980f6e4f0caa954d56f95c71985721348aa2532041b12485f3a58818b37ef7c4\
        dca8495db66fea32adcbf9cebcb1e1c19893a85beb9d751cbe913854ce058ee6c5983e3e9bb4276a1e39c2f40df5819a\
        3e928b720b3151b3f620d88fbcf0dca7bcb6ec66fb8ea57c10737a1d104d0f8e6e347dd0205e888ce869c084a4f2bdd5\
        bab7c67c1fb0069f10ba2f54b47b13b3577f55319871929f4df7fa42947981a9a7d9dbbb4de25e82be3a083928373259\
        519d44f826dae77bdbc9cfc3a9e1ea04980d311fdcf62e48def080ba2b0ef3cdf5f27c73bd2c2f22ef4b8b8831d77ec7\
        f4caf27af9a62ed3ba9cefccbd05c3b380a85bebdd33d8371287bc5927988ce9e3b3497b7a599b232f6ba80fd4f4915c\
        945b88899afe0710d4069efb94d7964db6ef584aff4b995e0744d383a31b4d1f34881722237a1a3021a97c6fb5eead31\
        df07f464fb0f699aded2\
        ";
    const FIXED: &str = "78014b4c8481a46438020057e20802";
    const STORED: &str = "7801010600f9ff73746f726564093c0292";

    fn bytes(hex: &str) -> Vec<u8> {
        let digits: Vec<u8> = hex
            .chars()
            .map(|c| u8::try_from(c.to_digit(16).unwrap()).unwrap())
            .collect();
        let (pairs, _) = digits.as_chunks::<2>();
        pairs.iter().map(|[high, low]| high << 4 | low).collect()
    }

    fn table() -> String {
        (0..300_u32)
            .map(|i| format!("{};satır {}\n", i.pow(2) % 97, i % 7))
            .collect()
    }

    #[test]
    fn every_kind_of_block_is_unpacked() {
        assert_eq!(zlib(&bytes(DYNAMIC), 1 << 20).unwrap(), table().as_bytes());
        assert_eq!(zlib(&bytes(FIXED), 100).unwrap(), b"aaaaaaaaaabcabcabcabc");
        assert_eq!(zlib(&bytes(STORED), 100).unwrap(), b"stored");
    }

    #[test]
    fn no_more_than_the_bound_comes_out() {
        let length = table().len();
        assert!(zlib(&bytes(DYNAMIC), length).is_ok());
        assert_eq!(
            zlib(&bytes(DYNAMIC), length.saturating_sub(1)),
            Err(Broken::TooLarge)
        );
        assert_eq!(zlib(&bytes(STORED), 5), Err(Broken::TooLarge));
    }

    #[test]
    fn no_changed_and_no_cut_stream_is_taken_for_another() {
        for packed in [DYNAMIC, FIXED, STORED] {
            let whole = bytes(packed);
            for at in 0..whole.len() {
                assert!(zlib(whole.get(..at).unwrap(), 1 << 16).is_err());
                for bit in 0..8 {
                    let mut changed = whole.clone();
                    *changed.get_mut(at).unwrap() ^= 1 << bit;
                    let same = zlib(&changed, 1 << 16) == zlib(&whole, 1 << 16);
                    assert!(zlib(&changed, 1 << 16).is_err() || same, "{at} {bit}");
                }
            }
        }
    }
}
