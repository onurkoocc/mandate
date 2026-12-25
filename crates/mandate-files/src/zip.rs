//! The parts of a ZIP file that a workbook uses: the central directory,
//! stored and deflated parts, checksums. Nothing encrypted, nothing split.

use std::collections::BTreeMap;

use crate::bytes::{crc32, u16_at, u32_at};
use crate::inflate::{Broken, inflate};
use crate::{FileFault, Limits};

struct Part {
    packed: bool,
    crc: u32,
    length: usize,
    size: usize,
    start: usize,
}

pub(crate) struct Zip<'a> {
    bytes: &'a [u8],
    parts: BTreeMap<String, Part>,
    left: usize,
}

const END: u32 = 0x0605_4b50;
const ENTRY: u32 = 0x0201_4b50;
const LOCAL: u32 = 0x0403_4b50;

fn size(n: u32) -> Option<usize> {
    if n == u32::MAX {
        return None;
    }
    usize::try_from(n).ok()
}

impl<'a> Zip<'a> {
    pub(crate) fn open(bytes: &'a [u8], limits: &Limits) -> Result<Zip<'a>, FileFault> {
        let parts = directory(bytes, limits)?;
        Ok(Zip {
            bytes,
            parts,
            left: limits.unpacked,
        })
    }

    pub(crate) fn has(&self, name: &str) -> bool {
        self.parts.contains_key(&name.to_ascii_lowercase())
    }

    pub(crate) fn read(&mut self, name: &str) -> Result<Vec<u8>, FileFault> {
        let missing = || FileFault::damaged(format!("the part {name} is missing"));
        let broken = || FileFault::damaged(format!("the part {name} cannot be unpacked"));
        let large = || FileFault::too_large(format!("the part {name} unpacks to too many bytes"));
        let part = self
            .parts
            .get(&name.to_ascii_lowercase())
            .ok_or_else(missing)?;
        if part.size > self.left {
            return Err(large());
        }
        let end = part.start.saturating_add(part.length);
        let data = self.bytes.get(part.start..end).ok_or_else(broken)?;
        let out = if part.packed {
            let (out, used) = inflate(data, part.size).map_err(|fault| match fault {
                Broken::Damaged => broken(),
                Broken::TooLarge => large(),
            })?;
            if used != data.len() {
                return Err(broken());
            }
            out
        } else {
            data.to_vec()
        };
        if out.len() != part.size || crc32(&out) != part.crc {
            return Err(broken());
        }
        self.left = self.left.saturating_sub(out.len());
        Ok(out)
    }
}

fn directory(bytes: &[u8], limits: &Limits) -> Result<BTreeMap<String, Part>, FileFault> {
    let broken = || FileFault::damaged("the list of parts of the workbook cannot be read");
    let first = bytes.len().saturating_sub(22 + 65_535);
    let end = (first..=bytes.len().saturating_sub(22))
        .rev()
        .find(|at| {
            let comment = u16_at(bytes, at.saturating_add(20)).map(usize::from);
            u32_at(bytes, *at) == Some(END)
                && comment.map(|n| at.saturating_add(22).saturating_add(n)) == Some(bytes.len())
        })
        .ok_or_else(broken)?;
    let short = |at: usize| u16_at(bytes, end.saturating_add(at)).ok_or_else(broken);
    let long = |at: usize| u32_at(bytes, end.saturating_add(at)).ok_or_else(broken);
    let count = usize::from(short(10)?);
    if short(4)? != 0 || short(6)? != 0 || short(8)? != short(10)? || count == 65_535 {
        return Err(broken());
    }
    if count > limits.parts {
        return Err(FileFault::too_large(format!("{count} parts")));
    }
    let mut at = size(long(16)?).ok_or_else(broken)?;
    let mut parts = BTreeMap::new();
    for _ in 0..count {
        let (name, part, next) = entry(bytes, at).ok_or_else(broken)?;
        if parts.insert(name.to_ascii_lowercase(), part).is_some() {
            return Err(FileFault::damaged(format!("the part {name} stands twice")));
        }
        at = next;
    }
    Ok(parts)
}

fn entry(bytes: &[u8], at: usize) -> Option<(String, Part, usize)> {
    let short = |offset: usize| u16_at(bytes, at.checked_add(offset)?);
    let long = |offset: usize| u32_at(bytes, at.checked_add(offset)?);
    let flags = short(8)?;
    let packed = match short(10)? {
        0 => false,
        8 => true,
        _ => return None,
    };
    if long(0)? != ENTRY || flags & 1 == 1 {
        return None;
    }
    let name_at = at.checked_add(46)?;
    let name_end = name_at.checked_add(usize::from(short(28)?))?;
    let name = std::str::from_utf8(bytes.get(name_at..name_end)?).ok()?;
    let next = name_end
        .checked_add(usize::from(short(30)?))?
        .checked_add(usize::from(short(32)?))?;
    let local = size(long(42)?)?;
    let local_name = local.checked_add(30)?;
    let local_end = local_name.checked_add(usize::from(u16_at(bytes, local.checked_add(26)?)?))?;
    if u32_at(bytes, local)? != LOCAL || bytes.get(local_name..local_end)? != name.as_bytes() {
        return None;
    }
    let extra = usize::from(u16_at(bytes, local.checked_add(28)?)?);
    let part = Part {
        packed,
        crc: long(16)?,
        length: size(long(20)?)?,
        size: size(long(24)?)?,
        start: local_end.checked_add(extra)?,
    };
    if !part.packed && part.length != part.size {
        return None;
    }
    Some((name.to_owned(), part, next))
}

/// A ZIP file of these parts, not compressed and without a time, so that the
/// same parts always give the same bytes.
pub(crate) fn pack(parts: &[(String, Vec<u8>)]) -> Result<Vec<u8>, FileFault> {
    let large = || FileFault::too_large("the workbook is too large to be written");
    let long = |n: usize| u32::try_from(n).map_err(|_| large());
    let short = |n: usize| u16::try_from(n).map_err(|_| large());
    let mut out = Vec::new();
    let mut list = Vec::new();
    for (name, body) in parts {
        let start = long(out.len())?;
        let mut head = Vec::new();
        for value in [20_u16, 0x0800, 0, 0, 0x0021] {
            head.extend(value.to_le_bytes());
        }
        head.extend(crc32(body).to_le_bytes());
        head.extend(long(body.len())?.to_le_bytes());
        head.extend(long(body.len())?.to_le_bytes());
        head.extend(short(name.len())?.to_le_bytes());
        head.extend(0_u16.to_le_bytes());
        out.extend(LOCAL.to_le_bytes());
        out.extend(&head);
        out.extend(name.as_bytes());
        out.extend(body);
        list.extend(ENTRY.to_le_bytes());
        list.extend(20_u16.to_le_bytes());
        list.extend(&head);
        list.extend([0; 10]);
        list.extend(start.to_le_bytes());
        list.extend(name.as_bytes());
    }
    let start = long(out.len())?;
    let count = short(parts.len())?;
    out.extend(&list);
    out.extend(END.to_le_bytes());
    out.extend([0; 4]);
    out.extend(count.to_le_bytes());
    out.extend(count.to_le_bytes());
    out.extend(long(list.len())?.to_le_bytes());
    out.extend(start.to_le_bytes());
    out.extend([0; 2]);
    Ok(out)
}
