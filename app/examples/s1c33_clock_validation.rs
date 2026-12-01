// SPDX-License-Identifier: GPL-3.0-only
// SPDX-FileCopyrightText: 2026 Noctyros
//! Opt-in S1C33 clock/display/save validation with genuine private firmware.
//! Usage: ROM CHECKPOINT PROFILE NEW_PRIVATE_OUTPUT ELAPSED_MS
use retrohatch::{
    core::{
        device::Button, mcu::MASTER_HZ, profile::DeviceProfile, s1c33::machine::Machine,
        state::sha256,
    },
    host::{
        emulator::Emulator,
        resume_clock::{ResumeClock, unix_millis},
        runner::Snapshot,
        saves::{SavePolicy, SaveTarget, Saves},
    },
};
use std::{
    fs,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
type Error = Box<dyn std::error::Error>;
fn machine(d: &Emulator) -> Result<Machine, Error> {
    Ok(Machine::restored(&d.save_state()?, d.rom_hash())?)
}
fn calendar(m: &Machine) -> [u8; 7] {
    let p = m.memory.peripherals.as_ref().unwrap();
    [0x1910, 0x1914, 0x1918, 0x191c, 0x1920, 0x1924, 0x1928].map(|a| p.io[a])
}
fn flush(
    s: &mut Saves,
    d: &mut Option<Emulator>,
    state: &mut Snapshot,
    running: &mut bool,
) -> Result<(), Error> {
    let end = Instant::now() + Duration::from_secs(20);
    while s.busy() {
        s.poll(d, state, running);
        if Instant::now() > end {
            return Err("Save worker timed out".into());
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    if let Some(e) = state.save_error.take() {
        return Err(e.into());
    }
    Ok(())
}
fn show_clock(d: &mut Emulator, out: &std::path::Path) -> Result<(), Error> {
    d.set_keep_screen_awake(false);
    // Let any deferred refresh reach the reference core's normal idle boundary.
    let end = d.time() + MASTER_HZ;
    while d.time() < end {
        d.advance_to((d.time() + MASTER_HZ / 100).min(end))?;
        d.drain_audio();
    }
    let attempts = if machine(d)?.memory.profile.nfc_pn512 {
        6
    } else {
        3
    };
    for attempt in 0..attempts {
        d.set_button(Button::B, true);
        d.advance_to(d.time() + MASTER_HZ / 5)?;
        d.drain_audio();
        d.set_button(Button::B, false);
        let end = d.time() + 3 * MASTER_HZ;
        while d.time() < end {
            d.advance_to((d.time() + MASTER_HZ / 100).min(end))?;
            d.drain_audio();
        }
        let file = if attempt == 0 {
            out.to_path_buf()
        } else {
            out.with_file_name(format!(
                "{}-attempt{}.png",
                out.file_stem().unwrap().to_string_lossy(),
                attempt + 1
            ))
        };
        fs::write(
            file,
            tg18::png::encode(128, 128, &d.color_display().ok_or("No LCD")?, 1),
        )?;
    }
    Ok(())
}
fn main() -> Result<(), Error> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() != 5 {
        return Err("Provide ROM, checkpoint, profile, new output and elapsed milliseconds".into());
    }
    let out = PathBuf::from(&args[3]);
    if out.exists() {
        return Err("Output exists; use a new disposable directory".into());
    }
    if std::env::var_os("RETROHATCH_DATA_DIR").map(PathBuf::from) != Some(out.clone()) {
        return Err("Set RETROHATCH_DATA_DIR to the new isolated output directory".into());
    }
    let parent = out
        .parent()
        .ok_or("Missing output parent")?
        .canonicalize()?;
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .canonicalize()?;
    if parent.starts_with(repo) || parent.ancestors().any(|p| p.join(".git").exists()) {
        return Err("Keep firmware diagnostics outside Git repositories".into());
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let protected = PathBuf::from(local).join("RetroHatch");
        let normalized = parent.to_string_lossy().replace('\\', "/").to_lowercase();
        let normalized = normalized.strip_prefix("//?/").unwrap_or(&normalized);
        let protected = protected
            .to_string_lossy()
            .replace('\\', "/")
            .to_lowercase();
        if normalized == protected || normalized.starts_with(&(protected + "/")) {
            return Err("Personal application data is never a test directory".into());
        }
    }
    fs::create_dir(&out)?;

    let image = fs::read(&args[0])?;
    let checkpoint = fs::read(&args[1])?;
    let rom_hash = sha256(&image);
    let state_hash = sha256(&checkpoint);
    let profile = DeviceProfile::parse(args[2].to_str().ok_or("Invalid profile")?)
        .ok_or("Unknown profile")?;
    let delta: u64 = args[4].to_str().ok_or("Invalid elapsed time")?.parse()?;
    let seed = Emulator::from_bytes(&image, profile)?.restored(&checkpoint)?;
    if !seed.supports_clock_resume() {
        return Err("Clock adapter unavailable for this firmware".into());
    }
    let old = machine(&seed)?;
    let native = seed.save_state()?;
    let base = unix_millis();
    let wall = Arc::new(AtomicU64::new(base));
    let make = || {
        let wall = wall.clone();
        Saves::with_clock(
            out.clone(),
            SavePolicy::default(),
            Arc::new(move || wall.load(Ordering::SeqCst)),
        )
    };
    let mut saves = make();
    let mut device = Some(seed);
    let mut state = Snapshot::default();
    let mut running = false;
    saves.save(device.as_ref().unwrap(), SaveTarget::Autosave)?;
    // One representative model covers physical slots/import/export; all models
    // exercise automatic resume, coherent capture and actual storage/restart.
    if profile == DeviceProfile::Ps {
        for n in 1..=3 {
            saves.save(device.as_ref().unwrap(), SaveTarget::Slot(n))?;
        }
        saves.export(device.as_ref().unwrap(), out.join("export.rhstate"))?;
    }
    flush(&mut saves, &mut device, &mut state, &mut running)?;
    saves.finish();
    drop(saves);
    wall.store(base + delta, Ordering::SeqCst);
    let mut saves = make();
    saves.start(device.as_ref().unwrap(), &mut state)?;
    flush(&mut saves, &mut device, &mut state, &mut running)?;
    let shifted = machine(device.as_ref().unwrap())?;
    let after = calendar(&shifted);
    let layout =
        retrohatch::host::s1c33_clock_layout::detect(&old).ok_or("No validated clock layout")?;
    use retrohatch::core::s1c33::memory::Bus;
    let mut reference = old.clone();
    let mut software_before = [0u8; 6];
    let mut software_after = [0u8; 6];
    let mut undone = shifted.clone();
    for (i, a) in layout.fields.into_iter().enumerate() {
        software_before[i] = reference.memory.read8(a)?;
        software_after[i] = undone.memory.read8(a)?;
        undone.memory.write8(a, software_before[i])?;
    }
    for a in [0x1910, 0x1914, 0x1918, 0x191c, 0x1920, 0x1924, 0x1928] {
        undone.memory.peripherals.as_mut().unwrap().io[a] =
            old.memory.peripherals.as_ref().unwrap().io[a];
    }
    undone.memory.peripherals.as_mut().unwrap().rtc_fraction =
        old.memory.peripherals.as_ref().unwrap().rtc_fraction;
    assert_eq!(
        undone.save_state(rom_hash)?,
        native,
        "Every noncalendar byte must remain exact"
    );
    let file = fs::read(
        saves
            .directory(device.as_ref().unwrap())
            .join("autosave.rhstate"),
    )?;
    let (again, status) =
        device
            .as_ref()
            .unwrap()
            .restored_for_resume(&file, true, base + delta)?;
    assert_eq!(status, ResumeClock::Adjusted(delta));
    assert_eq!(calendar(&machine(&again)?), after);
    let (disabled, status) = again.restored_for_resume(&file, false, base + delta)?;
    assert_eq!(status, ResumeClock::Disabled);
    assert_eq!(disabled.save_state()?, native);
    let (legacy, status) = again.restored_for_resume(&native, true, base + delta)?;
    assert_eq!(status, ResumeClock::Legacy);
    assert_eq!(legacy.save_state()?, native);
    if profile == DeviceProfile::Ps {
        for n in 1..=3 {
            saves.load(
                device.as_ref().unwrap(),
                saves
                    .directory(device.as_ref().unwrap())
                    .join(format!("slot{n}.rhstate")),
                false,
            )?;
            flush(&mut saves, &mut device, &mut state, &mut running)?;
            assert_eq!(device.as_ref().unwrap().save_state()?, native);
        }
        saves.load(device.as_ref().unwrap(), out.join("export.rhstate"), false)?;
        flush(&mut saves, &mut device, &mut state, &mut running)?;
        assert_eq!(device.as_ref().unwrap().save_state()?, native);
        *device.as_mut().unwrap() = again;
    }
    saves.exit(device.as_ref())?;
    flush(&mut saves, &mut device, &mut state, &mut running)?;
    saves.finish();
    drop(saves);
    let mut saves = make();
    saves.start(device.as_ref().unwrap(), &mut state)?;
    flush(&mut saves, &mut device, &mut state, &mut running)?;
    assert_eq!(calendar(&machine(device.as_ref().unwrap())?), after);
    assert_eq!(machine(device.as_ref().unwrap())?.cpu, shifted.cpu);
    saves.finish();
    show_clock(device.as_mut().unwrap(), &out.join("resumed.png"))?;
    let mut control = disabled;
    show_clock(&mut control, &out.join("disabled.png"))?;
    let report = format!(
        "profile={} elapsed_ms={delta} before={:02x?} after={:02x?} before_fraction={} after_fraction={} firmware_february={} software_before={software_before:?} software_after={software_after:?} noncalendar_state_exact=true repeated_resume=true exit_restart=true disabled_exact=true legacy_exact=true source_files_unchanged=true\n",
        profile.id(),
        calendar(&old),
        after,
        old.memory.peripherals.as_ref().unwrap().rtc_fraction,
        shifted.memory.peripherals.as_ref().unwrap().rtc_fraction,
        layout.february
    );
    assert_eq!(sha256(&fs::read(&args[0])?), rom_hash);
    assert_eq!(sha256(&fs::read(&args[1])?), state_hash);
    fs::write(out.join("result.txt"), &report)?;
    println!("{report}");
    Ok(())
}
