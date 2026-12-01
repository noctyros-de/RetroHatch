<!-- SPDX-License-Identifier: GPL-3.0-only -->
<!-- SPDX-FileCopyrightText: 2026 Noctyros -->
# S1C33 clock and calendar resume

Version 0.13.0 extends the existing UTC policy, save container, optional setting
and native suspension ledger. No CPU, peripheral execution, native save schema,
ROM identity, library index or manual-load behavior changes.

## Findings and shared implementation

The 13 tested images contain the same 77-instruction RTC reader. It holds the
RTC, reads seconds/minutes/hours and weekday at `0x301910/14/18/28`, converts BCD
into three binary clock bytes, and compares a stored previous weekday. A change
advances its software day **once**, then wraps day/month using a separate helper.
It does not read RTC month/day/year to obtain its visible date. A 31-day RTC-only
jump left the displayed dates unchanged or advanced only once, reproducing the
failure in P's, original iD and Plus Color.

The previous P's stop-bit experiment observed an LCD time cache, not proof of a
permanently independent clock source. New instruction traces show periodic RTC
reads and delayed normal LCD updates. The corrected test sequence confirms 17-hour
time adjustment; the long-jump test exposes the separate calendar problem.
Private historical evidence is retained unchanged.

`host/s1c33_clock_layout.rs` verifies all reader operations, relative return
branches, the complete month-limit helper, its 12-entry jump table, distinct RAM
byte destinations and both one-/two-prefix address forms. It derives six fields:
second, minute, hour, previous weekday, day and month. There is no per-ROM address
table. The one observed helper variation selects February 28 or 29. Existing
SHA-256 catalog/profile associations gate application eligibility; unknown or
unidentified firmware is not enabled just because it has the same size.

`host/s1c33_clock.rs` prevalidates the running/unheld RTC, BCD values, fractions,
software calendar and execution context. It advances the hardware calendar and
its subsecond phase, then independently advances the firmware's month/day by
whole elapsed days plus an already-pending weekday transition. Both calendar
origins and the manually configured time offset are retained. The final weekday
is stored to prevent the next ordinary firmware read from counting the jump twice.

Only seven hardware calendar bytes, RTC calendar fraction and six **decoded,
verified clock bytes** can change. Entire native snapshots compare byte-for-byte
after undoing only those changes, covering CPU, all other RAM, flash, LCD,
timers, pending interrupts, audio, RTC IRQ phase and emulated-time counters.
No code, care fields, age, health, evolution, firmware assets or original files
are patched. Ordinary firmware may react to the corrected time/date afterward;
there is no offline care simulation or replay of timer interrupts.

IRQ context, active prefixes, or execution inside the reader/month helper cause
an atomic, visible skipped correction. This prevents saved instructions holding
old register values from overwriting the correction. Stopped/held or invalid
clocks also remain unchanged. No speculative register repair is performed.

## Device calendar conventions

These firmwares expose a yearless month/day calendar. Original Plus Color v040
uses a fixed February 29; Hexagontchi and the other tested images use February 28.
This produces respectively 366- and 365-day repeating displayed calendars. The
adapter follows the decoded firmware behavior rather than inserting a Gregorian
year that the device does not have. December wraps to January. The separate RTC
has a BCD year byte and wraps 99 to 00; the LCD does not display that year.

## Firmware compatibility and evidence

All rows below use private user-provided firmware and disposable diagnostics.
No firmware, image captures, save files or personal paths are distributed.

| Model / source variant | Reader / calendar | Validation |
| --- | --- | --- |
| Plus Color v040: 2008-10-20, 2008-10-22, 2008-11-14 | Shared; February 29 | Three images |
| Hexagontchi v042, 2009-06-11 | Shared; February 28 | One image |
| Original iD v43, 2009-10-03 JP | Shared; February 28 | One 4-MiB image |
| iD Lovely Melody v48, 2010-09-17 JP | Shared; February 28 | One image |
| iD L Japanese | Shared; February 28 | Verified Japanese archive/import form |
| iD L English v53, 2012-04-30 | Shared; February 28 | Verified short-dump import form |
| iD L 15th Anniversary v54, 2011-09-05 | Shared; February 28 | One image |
| iD L Princess Spacy | Shared; February 28 | One image |
| P's | Shared; February 28 | One catalogued image; region not inferred |
| 4U+ Japanese / English translation | Shared; February 28 | Both catalogued images |
| File labelled iD v43, 2010-02-25, 8 MiB | Identity unconfirmed | Diagnostic only; not enabled |

Opt-in `s1c33_clock_validation` uses the real production save coordinator with an
injected UTC clock. It exercises 17 h + 125 ms, 25 h + 125 ms, 31-day and 365-day
intervals, displayed clock captures, repeated immutable-save restoration,
Save on Exit/restart, opt-out and metadata-less legacy loading. P's additionally
exercises all three physical slots and save import/export. A private independent
Python datetime oracle checks arithmetic in a cyclic leap/non-leap representative
year matching the actual helper; correct register values alone do not establish
LCD compatibility. First frames can be stale until ordinary firmware redraw.

For 4U, the normal B-button screen cycle includes room, garden and clock (Bandai
[official manual, printed page 7](https://bandainamco-bcpombucket1.s3.amazonaws.com/docs/answers/url/4543112920492.pdf)).
The diagnostic captures additional ordinary B presses; the application does not
synthesize input to synchronize its clock.

```text
cargo build --release --locked --example s1c33_clock_validation
s1c33_clock_validation ROM CHECKPOINT PROFILE NEW_PRIVATE_OUTPUT ELAPSED_MS
```

The tool requires a new external directory and matching `RETROHATCH_DATA_DIR`,
rejects personal RetroHatch AppData and Git ancestors, and verifies unchanged
source hashes. Optional `clock_resume_probe s1c33 ... --hardware PROFILE` retains
RTC-only controls, bounded instruction/RAM traces and screen checkpoints for
research. Its C disassembler was built privately from unchanged tamaemu sources;
no C frontend or disassembler is incorporated into the application.

The v0.12 host container and old native saves remain loadable. Manual slots and
imports stay exact; legacy native saves without explicit timestamps stay frozen.
UTC rollback/future dates, one-year bounds, opt-out and duplicate prevention
remain governed by the unchanged shared host policy. E0C6200, SPLB32,
Generalplus and Smart research are outside this change.

## Completed release checks

All 13 images passed the four elapsed-time scenarios, with independent arithmetic
checks and visible clock captures. Complete Rust regressions (217 library, 40 UI,
12 TG18 and two diagnostic tests), the existing Python MCU/S1C33 C-reference/PCM
comparisons, 106-package license inventory and release-tool regressions passed.
One existing interactive test remains ignored; no test deadline was weakened.

Two real P's Windows EXE startups verified one-time 17-hour correction and normal
subsequent resume. A controlled ten-second process suspension produced about
26 seconds of clock movement with about 15.4 seconds of emulated execution:
there was no CPU catch-up. Software clock reads can lag by one normal firmware
poll interval. Tests used isolated data/media roots, not personal AppData or a
changed Windows clock. Physical Windows sleep/hibernate is not established by
this process-suspension test.
