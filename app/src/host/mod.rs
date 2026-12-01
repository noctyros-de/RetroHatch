// SPDX-License-Identifier: GPL-3.0-only
// SPDX-FileCopyrightText: 2026 Noctyros
// Applies to original RetroHatch contributions; third-party provenance is retained below and in THIRD_PARTY_LICENSES.md.
//! Host services: worker scheduling, local ROM files, native dialogs and PCM output.
pub mod audio;
pub mod emulator;
pub mod platform;
pub mod roms;
pub mod runner;

pub mod performance;

pub mod saves;
pub mod settings;
pub mod storage;

pub mod fingerprints;
pub mod library;

pub mod pending_devices;

pub mod screenshots;

pub mod recording;

pub mod connection_v3_lcd;
pub mod figures;

pub use crate::resume_clock;

pub mod clock_adapters;

pub mod s1c33_clock;

pub mod s1c33_clock_layout;
