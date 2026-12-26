// SPDX-License-Identifier: MPL-2.0
use super::RUN;
use siglus_scene_vm::{
    host::{SiglusHost, SiglusHostConfig},
    render::Renderer,
    runtime::input::VmMouseButton,
};
use std::cell::RefCell;
use wasm_bindgen::prelude::*;

thread_local! {
    static PREPARED: RefCell<Option<Renderer>> = const { RefCell::new(None) };
}
#[wasm_bindgen(js_name=prepareRenderer)]
pub async fn prepare_renderer(canvas: web_sys::OffscreenCanvas) -> Result<(), JsValue> {
    console_error_panic_hook::set_once();
    if RUN.with_borrow(Option::is_some) {
        return Err("active Siglus session".into());
    }
    let renderer = Renderer::new_worker(canvas)
        .await
        .map_err(|e| JsValue::from_str(&format!("WebGL: {e:#}")))?;
    PREPARED.set(Some(renderer));
    Ok(())
}

#[wasm_bindgen(js_name=discardRenderer)]
pub fn discard_renderer() {
    PREPARED.take();
}

pub struct WebEngine {
    host: Box<SiglusHost>,
    viewport: (u32, u32),
    last: Option<f64>,
    closed: bool,
}
impl WebEngine {
    pub fn new(width: u32, height: u32) -> Result<Self, JsValue> {
        let renderer = PREPARED.take().ok_or("missing Worker renderer")?;
        let mut host = Box::new(
            SiglusHost::new_with_renderer_sync(SiglusHostConfig::new(".".into()), renderer)
                .map_err(|e| JsValue::from_str(&format!("Siglus boot: {e:#}")))?,
        );
        host.vm_mut()
            .ctx
            .audio
            .check_initialization()
            .map_err(|e| JsValue::from_str(&e.to_string()))?;
        let mut session = Self {
            host,
            viewport: (width, height),
            last: None,
            closed: false,
        };
        session.resize(width, height)?;
        Ok(session)
    }
    pub fn step(&mut self, now: f64) -> Result<(), JsValue> {
        let elapsed = self
            .last
            .replace(now)
            .map_or(16, |last| (now - last).clamp(1., 100.) as u32);
        self.closed = self
            .host
            .step(elapsed)
            .map_err(|e| JsValue::from_str(&format!("Siglus step: {e:#}")))?;
        Ok(())
    }
    pub fn resize(&mut self, w: u32, h: u32) -> Result<(), JsValue> {
        let (lw, lh) = self.host.logical_size();
        self.host
            .resize_with_logical_viewport(w, h, 1., lw, lh, 0, 0, w, h);
        self.viewport = (w, h);
        Ok(())
    }
    pub fn input(
        &mut self,
        kind: u32,
        x: f32,
        y: f32,
        code: i32,
        value: f32,
    ) -> Result<(), JsValue> {
        if matches!(kind, 1..=3) {
            let (lw, lh) = self.host.logical_size();
            self.host.mouse_move(
                x as f64 * lw as f64 / self.viewport.0 as f64,
                y as f64 * lh as f64 / self.viewport.1 as f64,
            );
        }
        let button = match code {
            1 => VmMouseButton::Left,
            2 => VmMouseButton::Right,
            _ => VmMouseButton::Middle,
        };
        match kind {
            1 => (),
            2 => self.host.mouse_down(button),
            3 => self.host.mouse_up(button),
            4 => self.host.key_down_code(code),
            5 => self.host.key_up_code(code),
            6 => self.host.mouse_wheel(value as i32),
            7 => {
                for b in [
                    VmMouseButton::Left,
                    VmMouseButton::Right,
                    VmMouseButton::Middle,
                ] {
                    self.host.mouse_up(b);
                }
            }
            _ => return Err("unknown input".into()),
        }
        Ok(())
    }
    pub fn pause(&mut self, _mask: u32) -> Result<(), JsValue> {
        self.last = None;
        Ok(())
    }
    pub fn request_close(&mut self) -> Result<(), JsValue> {
        self.host.save_before_exit();
        self.closed = true;
        Ok(())
    }
    pub fn take_closed(&mut self) -> bool {
        std::mem::take(&mut self.closed)
    }
}

#[wasm_bindgen(js_name=renderAudio)]
pub fn render_audio(out: &mut [f32]) {
    out.fill(0.);
    if out.len() > 32768 || out.len() % 2 != 0 {
        return;
    }
    RUN.with_borrow_mut(|slot| {
        if let Some(run) = slot
            .as_mut()
            .filter(|r| r.status == shinki_emu_abi::SESSION_RUNNING)
        {
            run.engine.host.vm_mut().ctx.audio.render_worker_audio(out);
        }
    })
}
