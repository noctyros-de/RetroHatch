<!-- SPDX-License-Identifier: GPL-3.0-only -->
<!-- SPDX-FileCopyrightText: 2026 Noctyros -->
# Unified clock synchronization on resume

## Shared host contract

Version 0.12.0 replaces TG18-specific timestamp writing with one host policy and
an explicit `ClockAdapter` capability for every published backend. The persistent
**Settings > Sync Clock on Resume** preference remains enabled by default, but
unverified devices cannot enable an adapter. No Smart research is included.

On automatic library reopening, restore the saved device, then add elapsed UTC
milliseconds to its verified clock/calendar state. Preserve its manually chosen
offset: never set the toy to Windows local time or apply a second timezone/DST
shift. Never execute missed CPU cycles, replay interrupts, accelerate emulation,
or directly modify hunger, happiness, health, age or other care data. Firmware
can naturally respond to the corrected calendar during subsequent ordinary play;
this feature does not promise that gameplay is independent of clock changes.

`host/resume_clock.rs` owns UTC validation, maximum elapsed duration and the
suspension ledger. `host/clock_adapters.rs` owns backend capabilities and clock
operations. `Emulator` dispatches operations; `Saves` supplies an injectable wall
clock and applies correction only on automatic reopening. Manual slot loads and
imports remain exact. Invalid/zero/future timestamps and intervals over 366 days
are skipped visibly. Legacy saves without explicit timestamps are never dated
from filesystem modification times. No network time service is involved.

The native worker observes monotonic gaps and subtracts emulated time already
executed. A gap of at least five unexecuted seconds rebases its pacer and audio
queue, preventing CPU catch-up on every backend. Compatible adapters then apply
only the unexecuted UTC duration. Manual pause and restore/load epochs reset the
ledger. Repeated observations cannot apply the same gap twice. This is native
worker suspension handling, not a browser frontend: RetroHatch currently has no
web frontend. The shared policy is lifecycle-independent, but actual browser
suspension and physical Windows suspend/resume remain unverified.

## Save container and compatibility

New persistent captures, including manual slots, autosaves, exports and Save on
Exit, wrap unchanged native backend state in a common integrity-checked container:

| Offset | Size | Meaning |
| --- | --- | --- |
| 0 | 8 | ASCII `RHCLK001` |
| 8 | 4 | Little-endian host version 1 |
| 12 | 8 | UTC Unix milliseconds at coherent capture |
| 20 | 4 | Native payload byte length |
| 24 | variable | Original `RTHSTATE` backend envelope and checksum |
| final | 32 | SHA-256 of host header and native payload |

Total size is bounded to 64 MiB. SHA-256 detects corruption; it is not a keyed
signature or protection against malicious authors. Both container layers are
validated before restoration/writing. Atomic replacement, validated backups,
ROM/profile identities, save directories and ROM overwrite guards are retained.

Native `save_state()` and exact native diagnostic snapshots are unchanged. Old
native saves remain readable. Explicit v0.11 TG18 `rh-resume-utc-v1` timestamps
are migrated on read; older metadata-less saves stay frozen. Older RetroHatch
versions cannot read the new host wrapper: export/load using 0.12.0 or later.
No automatic downgrade conversion or overwrite of old backups is performed.

Each reopening starts from the original saved state and computes its own interval,
not from the previously corrected in-memory device. Saving after correction
records the corrected state with a new anchor. Restore, repeat restore, save,
restart, disabled synchronization and exact manual loads have dedicated tests.

## Backend adapters and hardware findings

| Devices | Backend | Clock-resume support |
| --- | --- | --- |
| On Magic EN v058 | TG18 | Verified; existing external RTC and firmware refresh path |
| Meets Fairy v030, Magical v031, Fantasy v047, Pastel v055, Sanrio v056, Sweets v062 | TG18 | Verified; RTC, time of day and decoded software day counter |
| Other On editions / unknown TG18 firmware | TG18 | Unverified; disabled |
| P's, original iD, Lovely Melody, all iD L editions, Plus Color/Hexagontchi, 4U+ JP/English | S1C33 | Verified for the tested catalogued images; see [S1C33 clock evidence](S1C33_CLOCK_RESUME.md) |
| P1, P2, Angel, Genjintch, Morino, Umino, Yasashii | E0C6200 | Disabled: software calendar uses shared RAM/timer interrupts |
| Connection V3 EU | SPLB32 | Disabled: shared periodic timebase, no verified standalone calendar |
| Tama-Go (experimental) | Generalplus | Disabled: firmware software calendar, no verified clock-only API |

### TG18: Meets calendar correction

The existing upstream clock refresh signature calls an ARM time getter. In the
six tested Japanese images this getter reads SoC seconds/minutes/hours at
`0xC0040000` and a driver structure addressed by literal loads. Driver offsets
`+0x28` and `+0x2c` store the previous hour and software day count. It increments
the day only on a sampled 23-to-0 transition. Consequently, jumping time of day
alone loses whole offline days; the original clock reader cannot recover them.

The adapter validates the getter's complete register-access instruction sequence,
all driver literals and SRAM bounds/alignment before deriving its address. Sweets
has the same accesses but omits an unused return-value instruction. The normal
firmware clock-setting routines also write these exact clock fields. No per-ROM
RAM address table or guessed gameplay fields are used. Eligibility requires a
known, firmware-tested family plus the actual compatible driver ABI; a signature
alone does not enable unknown firmware. On Magic retains its verified legacy
external-RTC path.

The adapter prevalidates overflow, adds elapsed days plus a pending midnight
transition, and updates only those two clock words alongside the external
32,768 Hz RTC and SoC time-of-day bases. All other RAM, CPU state, emulated time
and IRQ state remain unchanged immediately after correction. The existing
one-shot firmware reader refreshes displayed calendar fields at the safe normal
main-context idle boundary; sleeping firmware reads the clock on ordinary wake.
No fake button, reset, forced CPU backlog or fabricated proprietary code is used.

A regression test found that a snapshot taken after an ARM day load but before
its STREQ could overwrite a correction with the old register value. Such snapshots
are now rejected atomically for clock correction: execution inside the validated
getter, or IRQ/FIQ context that can hide an interrupted getter, produces an
explicit skipped-sync status. Native state and the original instruction remain
unchanged. This is a conservative safety limitation; no guessed CPU-register
repair or extra execution is introduced. Normal play/save establishes a fresh
anchor, but the skipped offline interval is not silently retried.
The pending refresh already survives native snapshots. An expired hardware alarm
may cause ordinary wake; no offline sequence of alarms is replayed.

### S1C33: clock and calendar adapter (0.13.0)

The initial calendar-only experiments were insufficient: the first LCD frames
can show a cached time, and the firmware does not use RTC month/day/year as its
visible calendar. A shared, structurally verified 77-instruction RTC reader
updates binary time caches and a separate month/day calendar once when the
weekday changes. Bulk RTC-only jumps therefore lose whole days. The source
observations and original diagnostics are retained; they are not evidence that
P's can never synchronize.

The new adapter recognizes the reader and its month-limit helper, including every
load/store, return branch, month jump-table entry and RAM address. It derives six
clock byte addresses from the actual code and advances the software calendar
independently of the hardware calendar, preserving both origins. It checks the
existing firmware catalog, rejects ambiguous signatures and unsafe in-flight
reader/helper/interrupt contexts, and never executes missed CPU cycles or shared
IRQs. See the [per-model findings and validation](S1C33_CLOCK_RESUME.md).

## Validation and tools

`clock_resume_validation` uses the real production save coordinator, an injected
UTC clock, genuine private firmware and disposable directories. On Magic and all
six Meets editions passed 25-hour-plus-125-ms reopening, repeated resume,
Save on Exit/restart, three exact slots, import/export, disabled synchronization,
legacy loading and source-file hash preservation. Private LCD captures were
visually checked: all six Meets show 1/2 around 01:03 from 1/1 around 00:03;
Fairy additionally shows 2/1 after 31 days and 1/1 after 365 days. The software day
count and hardware counters match the requested intervals. On Magic and Fairy also passed restoration from naturally sleeping snapshots.
The LCD does not show
a year field, so internal day count rather than a visible year is checked.

Synthetic tests cover UTC/DST boundaries, calendar carries, pending midnight,
fractional seconds, strict driver recognition/rejection, atomic overflow,
unchanged CPU/gameplay RAM, version/integrity errors, legacy v0.11 migration,
all five native save payloads and suspension/double-application policy. Storage
tests verify both checksum layers and native/new-format backup continuity.
These tests do not establish compatibility of disabled devices.

```text
cargo build --release --locked --example clock_resume_validation
clock_resume_validation ROM CHECKPOINT NEW_PRIVATE_OUTPUT [ELAPSED_MS]
cargo test --locked --example clock_resume_probe
```

Both opt-in examples require a fresh external output and matching
`RETROHATCH_DATA_DIR`, reject personal AppData, and rehash source ROM/checkpoint
files unchanged. `clock_resume_probe` retains documented RTC stop/interrupt
experiments. Private firmware/state/LCD evidence is under external
`local/test-data/unified-clock-20261201/`; it must never be published. Existing
reference projects and personal saves are not modified.
