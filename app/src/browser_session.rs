// SPDX-License-Identifier: GPL-3.0-only
// SPDX-FileCopyrightText: 2026 Noctyros
//! Shared classic device session. Browser storage/audio remain outside emulation.
use crate::core::{
    device::{Button, Device},
    mcu::MASTER_HZ,
    p1::RomImage,
    profile::DeviceProfile,
    tamagotchi::Tamagotchi,
};

pub struct BrowserSession {
    pub device: Tamagotchi,
    pub rom: Vec<u8>,
    pub paused: bool,
    last_ms: Option<f64>,
    target: f64,
}
impl BrowserSession {
    pub fn new(rom: Vec<u8>, profile: DeviceProfile) -> Result<Self, String> {
        if !matches!(profile, DeviceProfile::P1 | DeviceProfile::P2) {
            return Err("The browser prototype supports P1 and P2 only".into());
        }
        let image = RomImage::decode_for_profile(&rom, profile).map_err(|e| e.to_string())?;
        let device = Tamagotchi::new(&image).map_err(|e| e.to_string())?;
        Ok(Self {
            device,
            rom,
            paused: false,
            last_ms: None,
            target: 0.0,
        })
    }
    pub fn suspend(&mut self) {
        self.last_ms = None;
        self.target = self.device.time() as f64;
        self.device.release_inputs();
        self.device.drain_audio();
    }
    /// A long animation-frame gap is suspension, never a backlog to replay.
    pub fn tick(&mut self, now_ms: f64, visible: bool) -> Result<Vec<i16>, String> {
        if !visible || self.paused || !now_ms.is_finite() {
            self.suspend();
            return Ok(Vec::new());
        }
        if let Some(last) = self.last_ms.replace(now_ms) {
            let dt = now_ms - last;
            if !(0.0..=250.0).contains(&dt) {
                self.suspend();
                self.last_ms = Some(now_ms);
                return Ok(Vec::new());
            }
            self.target += dt * MASTER_HZ as f64 / 1000.0;
            self.device
                .advance_to(self.target as u64)
                .map_err(|e| e.to_string())?;
        }
        Ok(self.device.drain_audio())
    }
    pub fn button(&mut self, index: usize, down: bool) {
        if let Some(button) = [Button::A, Button::B, Button::C].get(index) {
            self.device.set_button(*button, down && !self.paused);
        }
    }
    pub fn checkpoint(&self, utc_ms: u64) -> Result<Vec<u8>, String> {
        crate::resume_clock::encode_file(self.device.save_state()?, utc_ms)
    }
    /// Native schema and timestamp wrapper are shared. P1/P2 have no verified RTC adapter.
    pub fn restore(&mut self, bytes: &[u8]) -> Result<(), String> {
        let record = crate::resume_clock::decode_file(bytes)?;
        let replacement = self.device.restored(record.native)?;
        self.device = replacement;
        self.suspend();
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn session(profile: DeviceProfile) -> BrowserSession {
        BrowserSession::new([0x0f, 0xff].repeat(6144), profile).unwrap()
    }
    #[test]
    fn monotonic_pacing_has_no_hidden_paused_or_suspended_catchup() {
        let mut s = session(DeviceProfile::P1);
        s.tick(0.0, true).unwrap();
        for n in 1..=600 {
            s.tick(n as f64 * 100.0, true).unwrap();
        }
        assert!(s.device.time().abs_diff(MASTER_HZ * 60) < 10000);
        let before = s.device.time();
        s.tick(100000.0, true).unwrap();
        assert_eq!(s.device.time(), before);
        s.button(0, true);
        s.tick(100010.0, false).unwrap();
        assert_eq!(s.device.mcu.read(0xf40).unwrap(), 15);
        s.tick(200000.0, true).unwrap();
        assert_eq!(s.device.time(), before);
        s.paused = true;
        s.tick(200100.0, true).unwrap();
        assert_eq!(s.device.time(), before);
    }
    #[test]
    fn native_save_roundtrip_identity_and_corruption_are_atomic() {
        let mut s = session(DeviceProfile::P1);
        s.tick(0.0, true).unwrap();
        s.tick(20.0, true).unwrap();
        let file = s.checkpoint(12345).unwrap();
        let native = s.device.save_state().unwrap();
        s.tick(40.0, true).unwrap();
        s.restore(&file).unwrap();
        assert_eq!(s.device.save_state().unwrap(), native);
        s.restore(&file).unwrap();
        assert_eq!(s.device.save_state().unwrap(), native);
        let mut bad = file.clone();
        bad[30] ^= 1;
        assert!(s.restore(&bad).is_err());
        assert_eq!(s.device.save_state().unwrap(), native);
        assert!(session(DeviceProfile::P2).restore(&file).is_err());
        s.restore(&native).unwrap();
        assert_eq!(s.device.save_state().unwrap(), native);
    }
}
