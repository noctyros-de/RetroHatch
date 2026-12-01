// SPDX-License-Identifier: GPL-3.0-only
// SPDX-FileCopyrightText: 2026 Noctyros
//! Mobile web presentation around the existing classic MCU and LCD coverage.
use crate::{
    browser_session::BrowserSession,
    core::{device::Device, profile::DeviceProfile},
};
use eframe::egui::{self, Color32};
use std::{cell::RefCell, rc::Rc};
use wasm_bindgen::prelude::*;
thread_local! { static APP: RefCell<Option<Rc<RefCell<WebApp>>>> = const { RefCell::new(None) }; }
#[wasm_bindgen]
pub fn checkpoint_now() {
    APP.with(|app| {
        if let Some(app) = app.borrow().as_ref() {
            if let Ok(mut app) = app.try_borrow_mut() {
                if let Some(s) = &mut app.session {
                    s.suspend();
                }
                stop_audio();
                app.save(false);
            }
        }
    });
}
struct AppHandle(Rc<RefCell<WebApp>>);
impl eframe::App for AppHandle {
    fn persist_egui_memory(&self) -> bool {
        false
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.0.borrow_mut().ui(ui, frame);
    }
}
#[wasm_bindgen(module = "/web/platform.js")]
extern "C" {
    fn take_action() -> js_sys::Array;
    fn choose_rom();
    fn choose_save();
    fn export_save(data: &[u8], name: &str);
    fn persist(rom: &[u8], save: &[u8], profile: &str, identity: &str);
    fn play_samples(samples: &[i16]);
    fn stop_audio();
    fn unlock_audio();
    fn set_muted(muted: bool);
    fn viewport_metrics(width: f32, height: f32, ppp: f32);
    fn control_rect(name: &str, x: f32, y: f32, w: f32, h: f32);
    fn diagnostics(ticks: f64, instructions: f64, segments: u32, pc: u32, keys: u32);
    fn lifecycle_generation() -> u32;
}
#[wasm_bindgen]
pub async fn start() -> Result<(), JsValue> {
    let canvas = web_sys::window()
        .unwrap()
        .document()
        .unwrap()
        .get_element_by_id("retrohatch")
        .unwrap()
        .dyn_into::<web_sys::HtmlCanvasElement>()?;
    eframe::WebRunner::new()
        .start(
            canvas,
            eframe::WebOptions::default(),
            Box::new(|cc| {
                cc.egui_ctx.set_visuals(egui::Visuals::light());
                let app = Rc::new(RefCell::new(WebApp::default()));
                APP.with(|slot| *slot.borrow_mut() = Some(app.clone()));
                Ok(Box::new(AppHandle(app)))
            }),
        )
        .await
}
#[wasm_bindgen]
pub fn identify_rom(bytes: &[u8]) -> String {
    let hash = crate::core::state::hex(&crate::core::state::sha256(bytes));
    let known = crate::fingerprints::matches(&hash, crate::fingerprints::CATALOG);
    if known.len() == 1 {
        known[0].profile.id().into()
    } else {
        String::new()
    }
}
fn web_button(ui: &mut egui::Ui, name: &str) -> egui::Response {
    let r = ui.button(name);
    control_rect(
        name,
        r.rect.min.x,
        r.rect.min.y,
        r.rect.width(),
        r.rect.height(),
    );
    r
}
#[derive(Default)]
struct WebApp {
    session: Option<BrowserSession>,
    message: String,
    error: Option<String>,
    last_save: f64,
    last_generation: u32,
    reset_confirm: bool,
    muted: bool,
}
impl WebApp {
    fn save(&mut self, export: bool) {
        if let Some(s) = &self.session {
            match s.checkpoint(js_sys::Date::now() as u64) {
                Ok(data) => {
                    if export {
                        export_save(&data, &format!("{}-web.rhstate", s.device.profile.id()));
                    } else {
                        persist(&s.rom, &data, s.device.profile.id(), &s.device.identity());
                    }
                }
                Err(e) => self.error = Some(e),
            }
        }
    }
    fn actions(&mut self) {
        loop {
            let a = take_action();
            if a.length() == 0 {
                break;
            }
            match a.get(0).as_string().as_deref() {
                Some("rom") | Some("restore") => {
                    let result = (|| {
                        let rom = js_sys::Uint8Array::new(&a.get(1)).to_vec();
                        let requested =
                            DeviceProfile::parse(&a.get(3).as_string().unwrap_or_default())
                                .ok_or("Choose P1 or P2")?;
                        let hash = crate::core::state::hex(&crate::core::state::sha256(&rom));
                        let known: Vec<_> = crate::fingerprints::CATALOG
                            .iter()
                            .filter(|f| f.sha256 == hash)
                            .collect();
                        let profile = if known.len() == 1 {
                            known[0].profile
                        } else {
                            requested
                        };
                        let mut session = BrowserSession::new(rom, profile)?;
                        let save = js_sys::Uint8Array::new(&a.get(2)).to_vec();
                        if !save.is_empty() {
                            session.restore(&save)?;
                        }
                        Ok::<_, String>(session)
                    })();
                    match result {
                        Ok(s) => {
                            stop_audio();
                            self.session = Some(s);
                            self.message = "Ready. Progress stays in this browser.".into();
                            self.save(false);
                        }
                        Err(e) => self.error = Some(e),
                    }
                }
                Some("save") => {
                    if let Some(s) = &mut self.session {
                        match s.restore(&js_sys::Uint8Array::new(&a.get(1)).to_vec()) {
                            Ok(()) => {
                                stop_audio();
                                self.message = "Imported saved progress".into();
                                self.save(false);
                            }
                            Err(e) => self.error = Some(e),
                        }
                    }
                }
                Some("checkpoint") => {
                    if let Some(s) = &mut self.session {
                        s.suspend();
                    }
                    stop_audio();
                    self.save(false);
                }
                Some("ok") => self.message = a.get(1).as_string().unwrap_or_default(),
                Some("error") => self.error = Some(a.get(1).as_string().unwrap_or_default()),
                _ => {}
            }
        }
    }
}
impl eframe::App for WebApp {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let area = ctx.input(|i| i.viewport_rect());
        viewport_metrics(area.width(), area.height(), ctx.pixels_per_point());
        self.actions();
        let generation = lifecycle_generation();
        if self.last_generation != generation {
            self.last_generation = generation;
            if let Some(s) = &mut self.session {
                s.suspend();
            }
            stop_audio();
            self.save(false);
        }
        let now = ctx.input(|i| i.time) * 1000.0;
        let visible = !web_sys::window().unwrap().document().unwrap().hidden();
        if let Some(s) = &mut self.session {
            match s.tick(now, visible) {
                Ok(pcm) => play_samples(&pcm),
                Err(e) => {
                    s.paused = true;
                    self.error = Some(e);
                }
            }
        }
        if now - self.last_save > 15000.0 {
            self.save(false);
            self.last_save = now;
        }
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(Color32::from_rgb(229, 243, 231))
                    .inner_margin(12),
            )
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.horizontal_wrapped(|ui| {
                        if web_button(ui, "Import ROM").clicked() {
                            self.save(false);
                            choose_rom();
                        }
                        let active = self.session.is_some();
                        if ui
                            .add_enabled_ui(active, |ui| web_button(ui, "Save"))
                            .inner
                            .clicked()
                        {
                            self.save(false);
                        }
                        if ui
                            .add_enabled_ui(active, |ui| web_button(ui, "Export Save"))
                            .inner
                            .clicked()
                        {
                            self.save(true);
                        }
                        if ui
                            .add_enabled_ui(active, |ui| web_button(ui, "Import Save"))
                            .inner
                            .clicked()
                        {
                            choose_save();
                        }
                    });
                    ui.add_space(12.0);
                    ui.label(
                        self.session
                            .as_ref()
                            .map_or("RetroHatch Web", |s| s.device.profile.name()),
                    );
                    let size = crate::lcd_geometry::LCD_SIZE;
                    let width = ui
                        .available_width()
                        .min(440.0)
                        .min((ui.available_height() - 175.0).max(130.0) * size[0] / size[1]);
                    let (rect, _) = ui.allocate_exact_size(
                        egui::vec2(width, width * size[1] / size[0]),
                        egui::Sense::hover(),
                    );
                    let on = Color32::from_rgb(36, 48, 30);
                    let off = Color32::from_rgb(185, 199, 160);
                    ui.painter()
                        .rect_filled(rect, 0.0, Color32::from_rgb(200, 214, 177));
                    if let Some(s) = &self.session {
                        let display = s.device.display();
                        let scale = width / size[0];
                        let ppp = ctx.pixels_per_point();
                        for &(x, y, index, bit) in crate::lcd_geometry::PIXELS {
                            let snap = |v: f32| (v * ppp).round() / ppp;
                            let min = rect.min + egui::vec2(x, y) * scale;
                            let max = min + egui::vec2(10.0, 10.0) * scale;
                            ui.painter().rect_filled(
                                egui::Rect::from_min_max(
                                    egui::pos2(snap(min.x), snap(min.y)),
                                    egui::pos2(snap(max.x), snap(max.y)),
                                ),
                                0.0,
                                if display.segment(index as usize, bit) {
                                    on
                                } else {
                                    off
                                },
                            );
                        }
                        crate::lcd_render::paint(ui, rect, s.device.profile, &display, on, off);
                        diagnostics(
                            s.device.time() as f64,
                            s.device.mcu.instructions as f64,
                            display.nibbles.iter().map(|n| n.count_ones()).sum(),
                            s.device.cpu_state().pc as u32,
                            s.device.mcu.read(0xf40).unwrap_or(15) as u32,
                        );
                    } else {
                        ui.painter().text(
                            rect.center(),
                            egui::Align2::CENTER_CENTER,
                            "Import your P1 or P2 ROM",
                            egui::FontId::proportional(17.0),
                            on,
                        );
                    }
                    ui.add_space(14.0);
                    let mut pressed = [false; 3];
                    ui.horizontal(|ui| {
                        let size = ((ui.available_width() - 32.0) / 3.0).clamp(48.0, 70.0);
                        ui.add_space(((ui.available_width() - size * 3.0 - 16.0) / 2.0).max(0.0));
                        for (i, label) in ["A", "B", "C"].into_iter().enumerate() {
                            let r = ui.add_sized(
                                [size, size],
                                egui::Button::new(label)
                                    .corner_radius(size / 2.0)
                                    .fill(Color32::from_rgb(129, 181, 142)),
                            );
                            control_rect(
                                label,
                                r.rect.min.x,
                                r.rect.min.y,
                                r.rect.width(),
                                r.rect.height(),
                            );
                            pressed[i] = r.is_pointer_button_down_on() || r.clicked();
                            if r.clicked() {
                                unlock_audio();
                            }
                        }
                    });
                    let keyboard = ctx.input(|i| {
                        [
                            i.key_down(egui::Key::ArrowLeft),
                            i.key_down(egui::Key::ArrowDown),
                            i.key_down(egui::Key::ArrowRight),
                        ]
                    });
                    if let Some(s) = &mut self.session {
                        for i in 0..3 {
                            s.button(i, visible && (pressed[i] || keyboard[i]));
                        }
                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            if web_button(ui, if s.paused { "Resume" } else { "Pause" }).clicked() {
                                s.paused = !s.paused;
                                s.suspend();
                                stop_audio();
                                unlock_audio();
                            }
                            if web_button(ui, "Reset").clicked() {
                                self.reset_confirm = true;
                            }
                            if ui.checkbox(&mut self.muted, "Mute").changed() {
                                set_muted(self.muted);
                            }
                        });
                    }
                    ui.small("Left = A   Down = B   Right = C");
                    ui.small("P1/P2 pause while hidden. No offline gameplay or clock catch-up.");
                    ui.add_space(6.0);
                    ui.small(&self.message);
                });
            });
        if self.reset_confirm {
            egui::Window::new("Reset device?").collapsible(false).resizable(false).show(&ctx,|ui| {
                ui.label("This restarts the running device. Export a save first to keep its progress.");
                if web_button(ui,"Reset").clicked() {if let Some(s)=&mut self.session {s.device.reset();s.suspend();}self.reset_confirm=false;stop_audio();}
                if ui.button("Cancel").clicked() {self.reset_confirm=false;}
            });
        }
        if let Some(e) = self.error.clone() {
            egui::Window::new("Action failed")
                .collapsible(false)
                .show(&ctx, |ui| {
                    ui.label(e);
                    if ui.button("Close").clicked() {
                        self.error = None;
                    }
                });
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(16));
    }
}
