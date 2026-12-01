// SPDX-License-Identifier: GPL-3.0-only
// SPDX-FileCopyrightText: 2026 Noctyros
// Applies to original RetroHatch contributions; third-party provenance is retained below and in THIRD_PARTY_LICENSES.md.
//! Deterministic RetroHatch device core and host execution services.
pub mod browser_session;
pub mod core;
#[cfg(not(target_arch = "wasm32"))]
pub mod host;
#[path = "host/resume_clock.rs"]
pub mod resume_clock;
#[cfg(target_arch = "wasm32")]
mod web;
#[cfg(target_arch = "wasm32")]
#[path = "lcd_geometry.rs"]
#[rustfmt::skip]
mod lcd_geometry;
#[cfg(target_arch = "wasm32")]
#[path = "lcd_masks.rs"]
#[rustfmt::skip]
mod lcd_masks;
#[cfg(target_arch = "wasm32")]
mod lcd_render;
#[cfg(target_arch = "wasm32")]
extern crate self as retrohatch;

#[cfg(target_arch = "wasm32")]
#[path = "host/fingerprints.rs"]
mod fingerprints;
