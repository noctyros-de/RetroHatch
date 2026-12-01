// SPDX-License-Identifier: GPL-3.0-only
// SPDX-FileCopyrightText: 2026 Noctyros
//! Clock-only correction of the S1C33 RTC and structurally verified firmware calendar.
//! Register layout/control bits follow maragotchi/tamaemu src/periph.c (GPL);
//! No hardcoded firmware RAM offsets, missed IRQs or CPU execution are involved.
use super::clock_adapters::{Capability, ClockAdapter};
use crate::core::s1c33::{machine::Machine, memory::Bus, peripherals::Peripherals};
const REG: [usize; 7] = [0x1910, 0x1914, 0x1918, 0x191c, 0x1920, 0x1924, 0x1928];
fn decimal(v: u8) -> Result<u32, String> {
    if v & 15 > 9 || v >> 4 > 9 {
        return Err("Invalid RTC BCD value".into());
    }
    Ok((v >> 4) as u32 * 10 + (v & 15) as u32)
}
fn bcd(v: u32) -> u8 {
    ((v / 10) << 4 | (v % 10)) as u8
}
fn days(month: u32, year: u32) -> u32 {
    if month == 2 && year % 4 == 0 {
        29
    } else {
        [0, 31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31][month as usize]
    }
}
/// Validate first, then update only calendar bytes and their subsecond phase.
/// The RTC's two-digit year wraps 99 -> 00; it has no century register.
pub fn advance_calendar(p: &mut Peripherals, ms: u64) -> Result<(), String> {
    if ms > super::resume_clock::MAX_ELAPSED_MS {
        return Err("Clock interval exceeds one year".into());
    }
    if ms == 0 {
        return Ok(());
    }
    if p.io.len() <= 0x1928 {
        return Err("Truncated RTC register bank".into());
    }
    if p.io[0x1908] & 2 != 0 || p.io[0x190c] & 1 != 0 {
        return Err("RTC is stopped or held".into());
    }
    if !p.rtc_fraction.is_finite() || !(0.0..1.0).contains(&p.rtc_fraction) {
        return Err("Invalid RTC calendar phase".into());
    }
    let mut c = [0; 7];
    for i in 0..6 {
        c[i] = decimal(p.io[REG[i]])?;
    }
    c[6] = p.io[REG[6]] as u32;
    if c[0] >= 60
        || c[1] >= 60
        || c[2] >= 24
        || !(1..=12).contains(&c[4])
        || c[3] == 0
        || c[3] > days(c[4], c[5])
        || c[6] >= 7
    {
        return Err("Invalid RTC calendar".into());
    }
    let phase = p.rtc_fraction + (ms % 1000) as f64 / 1000.0;
    let total =
        c[2] as u64 * 3600 + c[1] as u64 * 60 + c[0] as u64 + ms / 1000 + phase.floor() as u64;
    let carries = total / 86400;
    let time = total % 86400;
    c[0] = (time % 60) as u32;
    c[1] = (time / 60 % 60) as u32;
    c[2] = (time / 3600) as u32;
    c[6] = (c[6] + carries as u32) % 7;
    for _ in 0..carries {
        c[3] += 1;
        if c[3] > days(c[4], c[5]) {
            c[3] = 1;
            c[4] += 1;
            if c[4] > 12 {
                c[4] = 1;
                c[5] = (c[5] + 1) % 100;
            }
        }
    }
    for i in 0..6 {
        p.io[REG[i]] = bcd(c[i]);
    }
    p.io[REG[6]] = c[6] as u8;
    p.rtc_fraction = phase.fract();
    Ok(())
}
impl ClockAdapter for Machine {
    fn clock_capability(&self) -> Capability {
        match self.memory.profile.key {
            "ps" | "plus-color" | "plus-color-hexa" | "id" | "id-melody" | "idl" | "idl-en"
            | "idl-princess" | "idl-15" | "4u" | "4u-en" => Capability::Available,
            _ => Capability::Unavailable(
                "No firmware-verified visible RTC calendar for this S1C33 family",
            ),
        }
    }
    fn advance_clock(&mut self, ms: u64) -> Result<(), String> {
        if let Capability::Unavailable(reason) = self.clock_capability() {
            return Err(reason.into());
        }
        if ms == 0 {
            return Ok(());
        }
        let layout = super::s1c33_clock_layout::detect(self)
            .ok_or("Unverified S1C33 calendar-reader ABI")?;
        if layout.busy(self) {
            return Err(super::clock_adapters::BUSY_CLOCK.into());
        }
        let old = self
            .memory
            .peripherals
            .as_ref()
            .ok_or("Missing RTC peripherals")?;
        let old_daytime = decimal(old.io[0x1918])? as u64 * 3600
            + decimal(old.io[0x1914])? as u64 * 60
            + decimal(old.io[0x1910])? as u64;
        let carry = (old_daytime
            + ms / 1000
            + (old.rtc_fraction + (ms % 1000) as f64 / 1000.0).floor() as u64)
            / 86400;
        let previous_weekday = old.io[0x1928];
        let mut next = old.clone();
        advance_calendar(&mut next, ms)?;
        let mut clock = [0u8; 6];
        for (i, a) in layout.fields.into_iter().enumerate() {
            clock[i] = self.memory.read8(a).map_err(|e| e.to_string())?;
        }
        let mut day = clock[4] as u32;
        let mut month = clock[5] as u32;
        // The recognized firmware helper has a yearless, fixed-February calendar.
        let lengths = [
            0,
            31,
            layout.february,
            31,
            30,
            31,
            30,
            31,
            31,
            30,
            31,
            30,
            31,
        ];
        if clock[3] > 6 || !(1..=12).contains(&month) || day == 0 || day > lengths[month as usize] {
            return Err("Invalid firmware calendar state".into());
        }
        if ms == 0 {
            return Ok(());
        }
        for _ in 0..carry + u64::from(clock[3] != previous_weekday) {
            day += 1;
            if day > lengths[month as usize] {
                day = 1;
                month = month % 12 + 1;
            }
        }
        let values = [
            decimal(next.io[0x1910])? as u8,
            decimal(next.io[0x1914])? as u8,
            decimal(next.io[0x1918])? as u8,
            next.io[0x1928],
            day as u8,
            month as u8,
        ];
        *self.memory.peripherals.as_mut().unwrap() = next;
        // All six byte addresses are validated RAM and the complete read/write ABI
        // above proves that they are clock fields. No pet or age field is changed.
        for (a, value) in layout.fields.into_iter().zip(values) {
            self.memory.write8(a, value).map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::s1c33::profile::HardwareProfile;
    fn peripheral(c: [u8; 7]) -> Peripherals {
        let mut p = Peripherals::new(HardwareProfile::find("id").unwrap());
        for (reg, value) in REG.into_iter().zip(c) {
            p.io[reg] = value;
        }
        p
    }
    #[test]
    fn clock_only_rollovers_preserve_every_noncalendar_field_and_user_offset() {
        for (before, ms, after) in [
            (
                [0x30, 0x15, 0x21, 0x31, 0x12, 0x25, 3],
                17 * 3600000,
                [0x30, 0x15, 0x14, 1, 1, 0x26, 4],
            ),
            (
                [0, 0, 0x23, 0x28, 2, 0x20, 0],
                25 * 3600000,
                [0, 0, 0, 1, 3, 0x20, 2],
            ),
            (
                [0, 0, 0x23, 0x28, 2, 0x10, 0],
                3600000,
                [0, 0, 0, 1, 3, 0x10, 1],
            ),
            (
                [0x59, 0x59, 0x23, 0x31, 0x12, 0x99, 6],
                1000,
                [0, 0, 0, 1, 1, 0, 0],
            ),
        ] {
            let mut p = peripheral(before);
            p.rtc_fraction = 0.25;
            let old = p.clone();
            advance_calendar(&mut p, ms).unwrap();
            assert_eq!(REG.map(|a| p.io[a]), after);
            assert_eq!(p.rtc_fraction, 0.25);
            for a in REG {
                p.io[a] = old.io[a];
            }
            assert_eq!(p, old);
        }
        let mut p = peripheral([0x59, 0x59, 0x23, 1, 1, 8, 2]);
        p.rtc_fraction = 0.875;
        advance_calendar(&mut p, 125).unwrap();
        assert_eq!(REG.map(|a| p.io[a]), [0, 0, 0, 2, 1, 8, 3]);
        assert_eq!(p.rtc_fraction, 0.0);
    }
    #[test]
    fn invalid_clock_controls_dates_phases_and_spans_are_atomic() {
        let p = peripheral([0, 0, 0, 1, 1, 8, 0]);
        for (at, value) in [
            (0x1908, 2),
            (0x190c, 1),
            (0x1910, 0x6a),
            (0x191c, 0),
            (0x1920, 13),
            (0x1928, 7),
        ] {
            let mut bad = p.clone();
            bad.io[at] = value;
            let old = bad.clone();
            assert!(advance_calendar(&mut bad, 1000).is_err());
            assert_eq!(bad, old);
        }
        let mut bad = p.clone();
        bad.rtc_fraction = 1.0;
        let old = bad.clone();
        assert!(advance_calendar(&mut bad, 1000).is_err());
        assert_eq!(bad, old);
        let mut bad = p.clone();
        assert!(
            advance_calendar(&mut bad, super::super::resume_clock::MAX_ELAPSED_MS + 1).is_err()
        );
        assert_eq!(bad, p);
    }
}

#[cfg(test)]
mod firmware_tests {
    use super::super::s1c33_clock_layout::{detect, tests::synthetic};
    use super::*;
    #[test]
    fn complete_clock_correction_preserves_every_other_byte_and_skips_torn_contexts() {
        for high in [false, true] {
            let mut m = synthetic(high);
            let layout = detect(&m).unwrap();
            for (a, value) in layout.fields.into_iter().zip([10, 43, 23, 0, 15, 3]) {
                m.memory.write8(a, value).unwrap();
            }
            let p = m.memory.peripherals.as_mut().unwrap();
            for (a, v) in REG.into_iter().zip([0x11, 0x43, 0x23, 1, 2, 8, 0]) {
                p.io[a] = v;
            }
            p.rtc_fraction = 0.25;
            let old = m.clone();
            let hash = [0; 32];
            let native = old.save_state(hash).unwrap();
            m.advance_clock(31 * 86400000 + 125).unwrap();
            assert_eq!(
                layout.fields.map(|a| m.memory.read8(a).unwrap()),
                [11, 43, 23, 3, 15, 4]
            );
            let mut undone = m.clone();
            for (i, a) in layout.fields.into_iter().enumerate() {
                undone.memory.write8(a, [10, 43, 23, 0, 15, 3][i]).unwrap();
            }
            for a in REG {
                undone.memory.peripherals.as_mut().unwrap().io[a] =
                    old.memory.peripherals.as_ref().unwrap().io[a];
            }
            undone.memory.peripherals.as_mut().unwrap().rtc_fraction = 0.25;
            assert_eq!(undone.save_state(hash).unwrap(), native);
            for (pc, level) in [
                (layout.getter.0 + 2, 0),
                (layout.helper.0 + 2, 0),
                (old.cpu.pc, 3),
            ] {
                let mut busy = old.clone();
                busy.cpu.pc = pc;
                busy.cpu.flags.level = level;
                let before = busy.save_state(hash).unwrap();
                assert_eq!(
                    busy.advance_clock(61200000).unwrap_err(),
                    super::super::clock_adapters::BUSY_CLOCK
                );
                assert_eq!(busy.save_state(hash).unwrap(), before);
                busy.advance_clock(0).unwrap();
            }
        }
    }
}
