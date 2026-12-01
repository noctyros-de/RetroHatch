// SPDX-License-Identifier: GPL-3.0-only
// SPDX-FileCopyrightText: 2026 Noctyros
//! Evidence-based clock adapters. Unavailable adapters reject correction atomically.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Capability {
    Available,
    Unavailable(&'static str),
}
pub trait ClockAdapter {
    fn clock_capability(&self) -> Capability;
    fn advance_clock(&mut self, _ms: u64) -> Result<(), String> {
        match self.clock_capability() {
            Capability::Unavailable(reason) => Err(reason.into()),
            Capability::Available => Err("Missing verified clock operation".into()),
        }
    }
}
macro_rules! unavailable {
    ($kind:ty,$reason:literal) => {
        impl ClockAdapter for $kind {
            fn clock_capability(&self) -> Capability {
                Capability::Unavailable($reason)
            }
        }
    };
}
unavailable!(
    crate::core::tamagotchi::Tamagotchi,
    "E0C6200 firmware owns the clock in shared RAM/timer interrupts; no verified clock-only API"
);
unavailable!(
    crate::core::s1c33::machine::Machine,
    "S1C33 calendar is distinct from the visible software clock; no verified clock-only setter"
);
unavailable!(
    crate::core::splb32::Machine,
    "SPLB32 exposes shared timebase interrupts, not a separate verified calendar"
);
unavailable!(
    crate::core::tamago::Machine,
    "Generalplus firmware owns the software calendar; no verified clock-only API"
);

fn word(image: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(image.get(at..at + 4)?.try_into().ok()?))
}
fn literal(image: &[u8], at: usize, op: u32) -> Option<u32> {
    let pc = at.checked_add(8)?;
    let offset = (op & 0xfff) as usize;
    word(
        image,
        if op & 0x800000 != 0 {
            pc.checked_add(offset)?
        } else {
            pc.checked_sub(offset)?
        },
    )
}
/// Recognize the actual ARM RTC getter, not a ROM hash or a guessed RAM address.
/// It reads C0040000 time, tracks the previous hour and increments the software
/// day count only on 23 -> 0. Verify every access and all three driver literals.
pub(crate) const BUSY_CLOCK: &str =
    "Clock correction skipped: firmware calendar update is in progress";
pub fn software_day_clock(image: &[u8]) -> Option<u32> {
    day_clock(image).map(|(driver, _, _)| driver)
}
fn day_clock(image: &[u8]) -> Option<(u32, u32, u32)> {
    let off = tg18::sigs::Pattern::parse(tg18::sigs::CLOCK_REFRESH_SIG).find(
        image,
        0,
        tg18::sigs::CODE_END,
    )?;
    let at = off + 8;
    let load = u16::from_le_bytes(image.get(at..at + 2)?.try_into().ok()?);
    if load & 0xff00 != 0x4b00 {
        return None;
    }
    let reader = word(image, ((at + 4) & !3) + (load as usize & 255) * 4)?;
    let start = reader.checked_sub(tg18::FLASH_BASE)? as usize;
    if reader & 3 != 0 || start > tg18::sigs::CODE_END - 84 {
        return None;
    }
    let instructions = [
        0xe59f3000, 0xe5932000, 0xe5802000, 0xe5932004, 0xe5802004, 0xe5933008, 0xe5803008,
        0xe59f2000, 0xe5922028, 0xe3520017, 0x03530000, 0x059f1000, 0x0591202c, 0x02822001,
        0x0581202c, 0xe59f2000, 0xe5823028, 0xe592302c, 0xe580300c,
    ];
    for (i, expected) in instructions.into_iter().enumerate() {
        let mask = if [0, 7, 11, 15].contains(&i) {
            0xfffff000
        } else {
            u32::MAX
        };
        if word(image, start + i * 4)? & mask != expected {
            return None;
        }
    }
    // Sweets omits the otherwise unused MOV r0,#0 before BX lr.
    let tail = word(image, start + 76)?;
    if tail != 0xe12fff1e && !(tail == 0xe3a00000 && word(image, start + 80)? == 0xe12fff1e) {
        return None;
    }
    if literal(image, start, word(image, start)?)? != tg18::sys::RTC_IRQ_BASE {
        return None;
    }
    let driver = literal(image, start + 28, word(image, start + 28)?)?;
    if driver < tg18::SRAM_BASE
        || driver & 3 != 0
        || driver.checked_add(48)? > tg18::SRAM_BASE + tg18::SRAM_SIZE as u32
    {
        return None;
    }
    for i in [11, 15] {
        if literal(image, start + i * 4, word(image, start + i * 4)?)? != driver {
            return None;
        }
    }
    Some((
        driver,
        reader,
        reader + if tail == 0xe12fff1e { 80 } else { 84 },
    ))
}
pub(crate) struct Tg18Clock<'a> {
    pub machine: &'a mut tg18::Machine,
}
/// Keep the verified device set separate from the shared clock algorithm.
/// The six existing Japanese profiles were tested; unknown and untested On
/// firmware must not opt in merely because a partial code signature matches.
pub(crate) fn supports_tg18(machine: &tg18::Machine) -> bool {
    let known = tg18::roms::identify(&machine.image);
    machine.can_refresh_clock()
        && (super::resume_clock::verified_tg18(tg18::code_hash(&machine.image))
            || (known.is_some_and(|k| k.region == "jp")
                && software_day_clock(&machine.image).is_some()))
}
impl ClockAdapter for Tg18Clock<'_> {
    fn clock_capability(&self) -> Capability {
        if supports_tg18(self.machine) {
            Capability::Available
        } else {
            Capability::Unavailable("Unverified TG18 clock driver")
        }
    }
    fn advance_clock(&mut self, ms: u64) -> Result<(), String> {
        if ms == 0 {
            return Ok(());
        }
        // Both words belong to the decoded RTC driver's clock state, not pet state.
        let correction = if let Some((driver, start, end)) = day_clock(&self.machine.image) {
            // A saved ARM store can still contain the old day in a register.
            // IRQ/FIQ can hide that interrupted instruction in a firmware stack.
            // Refuse the correction atomically rather than repairing CPU registers
            // or running firmware ahead to manufacture a safe resume point.
            if (start..end).contains(&self.machine.cpu.pc())
                || matches!(
                    self.machine.cpu.mode(),
                    tg18::cpu::MODE_IRQ | tg18::cpu::MODE_FIQ
                )
            {
                return Err(BUSY_CLOCK.into());
            }
            let now = self.machine.sys.rtc_irq.tod(self.machine.sys.game_time) as u64;
            let previous = self.machine.sys.peek32(driver + 40);
            let days = self.machine.sys.peek32(driver + 44);
            if previous > 23 {
                return Err("Invalid firmware RTC previous hour".into());
            }
            let pending = u32::from(previous == 23 && now / 3600 == 0);
            let precise = (self.machine.sys.rtc_irq.tod_base as f64 + self.machine.sys.game_time
                - self.machine.sys.rtc_irq.tod_set_at)
                .rem_euclid(86400.0);
            let carry = ((precise + ms as f64 / 1000.0) / 86400.0).floor() as u32;
            let days = days
                .checked_add(pending)
                .and_then(|v| v.checked_add(carry))
                .ok_or("Calendar overflow")?;
            Some((driver, days))
        } else {
            None
        };
        super::resume_clock::advance_tg18(self.machine, ms)?;
        if let Some((driver, days)) = correction {
            let hour = (self.machine.sys.rtc_irq.tod(self.machine.sys.game_time) / 3600) as u32;
            self.machine.sys.poke(driver + 40, &hour.to_le_bytes());
            self.machine.sys.poke(driver + 44, &days.to_le_bytes());
        }
        if ms > 0 {
            self.machine.request_clock_refresh();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    // Synthetic reader with the verified register-access ABI; no firmware data.
    fn image(with_return_value: bool) -> Vec<u8> {
        let mut b = vec![0; tg18::FLASH_SIZE];
        let sig = tg18::sigs::CLOCK_REFRESH_SIG
            .replace(' ', "")
            .replace("??", "00");
        for i in (0..sig.len()).step_by(2) {
            b[0x100 + i / 2] = u8::from_str_radix(&sig[i..i + 2], 16).unwrap();
        }
        b[0x108..0x10a].copy_from_slice(&0x4b3du16.to_le_bytes());
        b[0x200..0x204].copy_from_slice(&(tg18::FLASH_BASE + 0x300).to_le_bytes());
        let ops: [u32; 21] = [
            0xe59f3058,
            0xe5932000,
            0xe5802000,
            0xe5932004,
            0xe5802004,
            0xe5933008,
            0xe5803008,
            0xe59f2044,
            0xe5922028,
            0xe3520017,
            0x03530000,
            0x059f1034,
            0x0591202c,
            0x02822001,
            0x0581202c,
            0xe59f2024,
            0xe5823028,
            0xe592302c,
            0xe580300c,
            if with_return_value {
                0xe3a00000
            } else {
                0xe12fff1e
            },
            0xe12fff1e,
        ];
        for (i, op) in ops.iter().enumerate() {
            b[0x300 + i * 4..0x304 + i * 4].copy_from_slice(&op.to_le_bytes());
        }
        b[0x360..0x364].copy_from_slice(&tg18::sys::RTC_IRQ_BASE.to_le_bytes());
        b[0x368..0x36c].copy_from_slice(&(tg18::SRAM_BASE + 0x100).to_le_bytes());
        b
    }
    #[test]
    fn getter_recognition_checks_instructions_addresses_and_both_return_variants() {
        let driver = tg18::SRAM_BASE + 0x100;
        for variant in [false, true] {
            let good = image(variant);
            assert_eq!(software_day_clock(&good), Some(driver));
            for at in [0x100, 0x108, 0x304, 0x334, 0x34c, 0x360, 0x36b] {
                let mut bad = good.clone();
                bad[at] ^= 0x80;
                assert_eq!(software_day_clock(&bad), None, "{at:x}");
            }
        }
        assert_eq!(software_day_clock(&[]), None);
    }
    #[test]
    fn an_interrupted_day_store_must_not_overwrite_offline_calendar_correction() {
        let image = Arc::new(image(true));
        let mut m = tg18::Machine::new(image.clone(), &image, 123456.0);
        let driver = software_day_clock(&image).unwrap();
        m.sys.rtc_irq.tod_base = 0;
        m.sys.poke(driver + 40, &23u32.to_le_bytes());
        m.sys.poke(driver + 44, &7u32.to_le_bytes());
        // A genuine ARM STREQ after the getter loaded and incremented the old day.
        m.cpu.r[15] = tg18::FLASH_BASE + 0x338;
        m.cpu.r[1] = driver;
        m.cpu.r[2] = 8;
        m.cpu.cpsr |= tg18::cpu::FLAG_Z;
        let cpu = m.cpu.state();
        let sram = m.sys.sram.clone();
        let ticks = m.sys.rtc.ticks(m.sys.game_time);
        assert_eq!(
            Tg18Clock { machine: &mut m }
                .advance_clock(90000000)
                .unwrap_err(),
            BUSY_CLOCK
        );
        assert_eq!(m.cpu.state(), cpu);
        assert_eq!(m.sys.sram, sram);
        assert_eq!(m.sys.rtc.ticks(m.sys.game_time), ticks);
        m.cpu.step(&mut m.sys);
        assert_eq!(
            m.sys.peek32(driver + 44),
            8,
            "Original in-flight store completes unchanged"
        );
        for mode in [tg18::cpu::MODE_IRQ, tg18::cpu::MODE_FIQ] {
            m.cpu.set_mode(mode);
            m.cpu.r[15] = tg18::FLASH_BASE + 0x1000;
            let before = m.cpu.state();
            let sram = m.sys.sram.clone();
            assert_eq!(
                Tg18Clock { machine: &mut m }
                    .advance_clock(90000000)
                    .unwrap_err(),
                BUSY_CLOCK
            );
            assert_eq!(m.cpu.state(), before);
            assert_eq!(m.sys.sram, sram);
            assert_eq!(m.sys.rtc.ticks(m.sys.game_time), ticks);
        }
    }
    #[test]
    fn day_carry_pending_midnight_fractional_time_and_failure_are_atomic() {
        let image = Arc::new(image(true));
        let mut m = tg18::Machine::new(image.clone(), &image, 123456.0);
        let driver = software_day_clock(&image).unwrap();
        for (tod, previous, days, ms, expected_days, expected_tod) in [
            (86399, 23, 30, 1125, 31, 0), // Month/year conversion is left to firmware.
            (0, 23, 365, 90000000, 367, 3600), // Already-pending midnight plus 25 hours.
            (100, 0, 9, 0, 9, 100),
            (43200, 12, 30, 172800000, 32, 43200),
        ] {
            m.sys.rtc_irq.tod_base = tod;
            m.sys.rtc_irq.tod_set_at = 0.0;
            m.sys.poke(driver + 40, &(previous as u32).to_le_bytes());
            m.sys.poke(driver + 44, &(days as u32).to_le_bytes());
            let cpu = m.cpu.state();
            let ram = m.sys.ram.clone();
            let irq = m.sys.rtc_irq.fired;
            Tg18Clock { machine: &mut m }.advance_clock(ms).unwrap();
            assert_eq!(m.sys.peek32(driver + 44), expected_days);
            assert_eq!(m.sys.rtc_irq.tod(m.sys.game_time), expected_tod);
            assert_eq!(m.cpu.state(), cpu);
            assert_eq!(m.sys.ram, ram);
            assert_eq!(m.sys.rtc_irq.fired, irq);
            assert_eq!(m.executed, 0);
        }
        m.sys.poke(driver + 44, &u32::MAX.to_le_bytes());
        let ticks = m.sys.rtc.ticks(m.sys.game_time);
        let sram = m.sys.sram.clone();
        assert!(
            Tg18Clock { machine: &mut m }
                .advance_clock(86400000)
                .is_err()
        );
        assert_eq!(m.sys.rtc.ticks(m.sys.game_time), ticks);
        assert_eq!(m.sys.sram, sram);
    }
}
