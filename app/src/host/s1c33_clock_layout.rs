// SPDX-License-Identifier: GPL-3.0-only
// SPDX-FileCopyrightText: 2026 Noctyros
//! Structural recognition of the firmware RTC reader and its month/day updater.
//! Patterns describe S1C33 ISA operations, not a per-ROM address table or payload.
use crate::core::s1c33::{machine::Machine, profile::HardwareProfile};
#[derive(Clone, Debug)]
pub struct Layout {
    /// Binary second, minute, hour, previous weekday, day, month.
    pub fields: [u32; 6],
    pub getter: (u32, u32),
    pub helper: (u32, u32),
    pub february: u32,
}
#[derive(Clone, Copy)]
struct Op {
    start: u32,
    end: u32,
    word: u16,
    n: u32,
    ext: u32,
}
fn half(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?))
}
fn op(b: &[u8], base: u32, at: u32) -> Option<Op> {
    let mut pos = at.checked_sub(base)? as usize;
    let mut n = 0;
    let mut ext = 0;
    let mut word = half(b, pos)?;
    while word >> 13 == 6 {
        if n == 2 {
            return None;
        }
        ext = (ext << 13) | (word & 0x1fff) as u32;
        n += 1;
        pos += 2;
        word = half(b, pos)?;
    }
    Some(Op {
        start: at,
        end: base + pos as u32 + 2,
        word,
        n,
        ext,
    })
}
fn signed(v: u32, bits: u32) -> u32 {
    let sign = 1 << (bits - 1);
    (v ^ sign).wrapping_sub(sign)
}
impl Op {
    fn imm(self) -> u32 {
        let v = (self.ext << 6) | ((self.word >> 4) & 63) as u32;
        if self.n < 2 {
            signed(v, 6 + 13 * self.n)
        } else {
            v
        }
    }
    fn target(self) -> u32 {
        let low = (self.word & 255) as u32;
        let off = match self.n {
            0 => signed(low, 8).wrapping_mul(2),
            1 => (signed(self.ext, 13) << 9) | (low << 1),
            _ => (self.ext << 9) | (low << 1),
        };
        (self.end - 2).wrapping_add(off)
    }
}
const GET: [u16; 77] = [
    0x0202, 0x1c00, 0x6c04, 0x3045, 0xa555, 0x6044, 0x3046, 0xa566, 0x6044, 0x3047, 0xa577, 0x6104,
    0x3044, 0xa549, 0x6c08, 0x6c04, 0x3c48, 0x2e58, 0x70f8, 0x8845, 0x7075, 0x2e54, 0x8c24, 0x2254,
    0x8c14, 0x2248, 0x6c04, 0x3448, 0x2e65, 0x70f5, 0x8846, 0x7076, 0x2e64, 0x8c24, 0x2264, 0x8c14,
    0x2245, 0x6c04, 0x3445, 0x2e75, 0x70f5, 0x8847, 0x7037, 0x2e74, 0x8c24, 0x2274, 0x8c14, 0x2245,
    0x6c04, 0x3445, 0x6c05, 0x2454, 0x2a94, 0x1800, 0x6c01, 0x2412, 0x3459, 0x6c00, 0x2406, 0x2e27,
    0x6017, 0x1d00, 0xa577, 0x3414, 0xa544, 0x2a24, 0x1200, 0x2404, 0x6014, 0x3404, 0xa544, 0x68c4,
    0x1700, 0x6c14, 0x3404, 0x0242, 0x0640,
];
const MONTH: [u16; 25] = [
    0xa564, 0x68b4, 0x1113, 0xa577, 0x8c24, 0x6c05, 0x2254, 0x3044, 0x0684, 0x69c7, 0x170e, 0x2e74,
    0x1f0b, 0x6c17, 0x69e7, 0x1709, 0x2e74, 0x1f06, 0x6c17, 0x69f7, 0x1704, 0x2e74, 0x6c17, 0x2e74,
    0x0640,
];
fn ram(p: HardwareProfile, a: u32) -> bool {
    [
        (p.a0ram_base, p.a0ram_size),
        (p.ivram_base, p.ivram_size),
        (p.dstram_base, p.dstram_size),
    ]
    .into_iter()
    .any(|(b, n)| a >= b && a - b < n)
}
fn candidate(b: &[u8], p: HardwareProfile, start: u32) -> Option<Layout> {
    let mut at = start;
    let mut code = Vec::new();
    for (i, w) in GET.into_iter().enumerate() {
        let o = op(b, p.rom_base, at)?;
        let matches = if [2, 15, 26, 37, 48, 50, 54, 57].contains(&i) {
            o.word & 0xfc0f == w && o.n > 0
        } else if [1, 53, 61, 66, 72].contains(&i) {
            o.word & 0xff00 == w
        } else {
            o.word == w && o.n == 0
        };
        if !matches {
            return None;
        }
        code.push(o);
        at = o.end;
    }
    if code[2].imm() != 0x301910 || code[15].imm() != 0x30190c {
        return None;
    }
    if [53, 66, 72]
        .iter()
        .any(|&i| code[i].target() != code[75].start)
    {
        return None;
    }
    let helper = code[61].target();
    let mut h = Vec::new();
    let mut pos = helper;
    for (i, w) in MONTH.into_iter().enumerate() {
        let o = op(b, p.rom_base, pos)?;
        if i == 5 {
            if o.word & 0xfc0f != w || o.n != 2 {
                return None;
            }
        } else if i == 9 {
            if ![0x69c7, 0x69d7].contains(&o.word) || o.n != 0 {
                return None;
            }
        } else if o.word != w || o.n != 0 {
            return None;
        }
        pos = o.end;
        h.push(o);
    }
    if pos != start {
        return None;
    }
    let table = h[5].imm().checked_sub(p.rom_base)? as usize;
    for (i, kind) in [19, 19, 9, 19, 14, 19, 14, 19, 19, 14, 19, 14]
        .into_iter()
        .enumerate()
    {
        let target = u32::from_le_bytes(b.get(table + i * 4..table + i * 4 + 4)?.try_into().ok()?);
        if target != h[kind].start {
            return None;
        }
    }
    let fields = [26, 37, 48, 50, 54, 57].map(|i| code[i].imm());
    if fields.iter().any(|&a| !ram(p, a))
        || fields
            .iter()
            .enumerate()
            .any(|(i, a)| fields[..i].contains(a))
    {
        return None;
    }
    Some(Layout {
        fields,
        getter: (start, at),
        helper: (helper, pos),
        february: if h[9].word == 0x69d7 { 29 } else { 28 },
    })
}
pub fn detect(m: &Machine) -> Option<Layout> {
    let b = m.memory.flash();
    let p = m.memory.profile;
    let mut found = None;
    // EXT + EXT + LD.W r4,0x301910. Every subsequent access is checked above.
    for (i, _) in b
        .chunks_exact(2)
        .enumerate()
        .filter(|(_, w)| *w == [6, 0xc0])
    {
        let at = i * 2;
        if b.get(at..at + 6) != Some(&[6, 0xc0, 0x64, 0xc0, 4, 0x6d]) {
            continue;
        }
        if let Some(layout) = candidate(b, p, p.rom_base.checked_add(at as u32)?.checked_sub(6)?) {
            if found.is_some() {
                return None;
            }
            found = Some(layout);
        }
    }
    found
}
impl Layout {
    pub fn busy(&self, m: &Machine) -> bool {
        m.cpu.flags.level > 0
            || m.cpu.ext_count != 0
            || [self.getter, self.helper]
                .into_iter()
                .any(|(a, b)| (a..b).contains(&m.cpu.pc))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    fn literal(rd: u16, value: u32, two: bool) -> Vec<u16> {
        let mut v = vec![];
        if two {
            v.push(0xc000 | ((value >> 19) & 8191) as u16);
        }
        v.push(0xc000 | ((value >> 6) & 8191) as u16);
        v.push(0x6c00 | (((value & 63) as u16) << 4) | rd);
        v
    }
    pub(crate) fn synthetic(high: bool) -> Machine {
        synthetic_february(high, 28)
    }
    pub(crate) fn synthetic_february(high: bool, february: u32) -> Machine {
        let p = HardwareProfile::find("ps").unwrap();
        let base = p.rom_base;
        let mut image = vec![0xff; p.rom_size as usize];
        let mut write = |at: u32, words: &[u16]| {
            for (i, w) in words.iter().enumerate() {
                let off = (at - base) as usize + i * 2;
                image[off..off + 2].copy_from_slice(&w.to_le_bytes());
            }
        };
        let helper = base + 0x400;
        let table = base + 0x1000;
        let start = helper + 54;
        let mut h = Vec::new();
        let mut at = helper;
        for (i, w) in MONTH.into_iter().enumerate() {
            h.push(at);
            let words = if i == 5 {
                literal(5, table, true)
            } else {
                vec![if i == 9 && february == 29 { 0x69d7 } else { w }]
            };
            write(at, &words);
            at += words.len() as u32 * 2;
        }
        let field_base = if high { p.dstram_base + 0x100 } else { 0x1000 };
        let fields = [0, 1, 2, 3, 4, 5].map(|i| field_base + i);
        let mut ins = Vec::new();
        let mut addrs = Vec::new();
        let mut pos = start;
        for (i, w) in GET.into_iter().enumerate() {
            addrs.push(pos);
            let val = match i {
                2 => Some(0x301910),
                15 => Some(0x30190c),
                26 => Some(fields[0]),
                37 => Some(fields[1]),
                48 => Some(fields[2]),
                50 => Some(fields[3]),
                54 => Some(fields[4]),
                57 => Some(fields[5]),
                _ => None,
            };
            let words = if let Some(v) = val {
                literal(w & 15, v, v >= 0x40000)
            } else if i == 1 {
                vec![0xc000, w]
            } else {
                vec![w]
            };
            pos += words.len() as u32 * 2;
            ins.push(words);
        }
        for (i, words) in ins.iter_mut().enumerate() {
            if [53, 66, 72, 61].contains(&i) {
                let target = if i == 61 { helper } else { addrs[75] };
                words[0] |= ((target.wrapping_sub(addrs[i]) as i32 / 2) as u16) & 255;
            }
            write(addrs[i], words);
        }
        drop(write);
        for (i, k) in [19, 19, 9, 19, 14, 19, 14, 19, 19, 14, 19, 14]
            .into_iter()
            .enumerate()
        {
            image[0x1000 + i * 4..0x1004 + i * 4].copy_from_slice(&h[k].to_le_bytes());
        }
        let reset = (p.ttbr_reset - base) as usize;
        image[reset..reset + 4].copy_from_slice(&(base + 0x200).to_le_bytes());
        Machine::new(&image, p).unwrap()
    }
    #[test]
    fn original_plus_color_and_later_calendar_rules_are_explicitly_distinguished() {
        for feb in [28, 29] {
            let m = synthetic_february(true, feb);
            assert_eq!(detect(&m).unwrap().february, feb);
        }
    }
    #[test]
    fn decoder_recognizes_both_ram_forms_and_rejects_changed_code_and_jump_tables() {
        for high in [false, true] {
            let m = synthetic(high);
            let layout = detect(&m).unwrap();
            let base = m.memory.profile.rom_base;
            assert_eq!(layout.fields[0], if high { 0x84100 } else { 0x1000 });
            // Corrupt each checked instruction outside relocatable address operands.
            let mut at = layout.getter.0;
            for i in 0..GET.len() {
                let o = op(m.memory.flash(), base, at).unwrap();
                at = o.end;
                if [1, 2, 15, 26, 37, 48, 50, 53, 54, 57, 61, 66, 72].contains(&i) {
                    continue;
                }
                let mut image = m.memory.flash().to_vec();
                image[(o.end - base - 2) as usize] ^= 0x80;
                let bad = Machine::new(&image, m.memory.profile).unwrap();
                assert!(detect(&bad).is_none(), "{i}");
            }
            let mut image = m.memory.flash().to_vec();
            image[0x1000] ^= 2;
            assert!(detect(&Machine::new(&image, m.memory.profile).unwrap()).is_none());
        }
    }
}
