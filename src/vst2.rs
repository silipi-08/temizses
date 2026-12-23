//! Saf Rust VST 2.4 C ABI sarmalayıcısı (Equalizer APO / `audiodg.exe` uyumlu).
//!
//! Tek parametre (`0`): `Guc`
//! - `[0.000, 0.125)` -> Kapali (bypass)
//! - `[0.125, 0.375)` -> Hafif (15 dB)
//! - `[0.375, 0.625)` -> Orta (30 dB)
//! - `[0.625, 0.875)` -> Otomatik (varsayılan `0.75`, `AutoGuc`)
//! - `[0.875, 1.000]` -> Tam (100 dB)

use crate::auto_guc::AutoGuc;
use crate::denoiser::{Denoiser, HOP};
use crate::guc::Guc;
use std::collections::VecDeque;
use std::ffi::{c_char, c_void};
use std::panic::{catch_unwind, AssertUnwindSafe};

pub const VST_MAGIC: i32 = 0x5673_7450; // 'VstP'
pub const UNIQUE_ID: i32 = 0x544D_5A53; // 'TMZS'
pub const PLUGIN_VERSION: i32 = 1000;
pub const EFF_FLAGS_CAN_REPLACING: i32 = 1 << 4;
const FIFO_KAPASITE: usize = 8192;

// VST 2.4 opcodes
pub const EFF_OPEN: i32 = 0;
pub const EFF_CLOSE: i32 = 1;
pub const EFF_GET_PROGRAM: i32 = 3;
pub const EFF_GET_PROGRAM_NAME: i32 = 5;
pub const EFF_GET_PARAM_LABEL: i32 = 6;
pub const EFF_GET_PARAM_DISPLAY: i32 = 7;
pub const EFF_GET_PARAM_NAME: i32 = 8;
pub const EFF_SET_SAMPLE_RATE: i32 = 10;
pub const EFF_SET_BLOCK_SIZE: i32 = 11;
pub const EFF_MAINS_CHANGED: i32 = 12;
pub const EFF_GET_PLUG_CATEGORY: i32 = 35;
pub const EFF_GET_EFFECT_NAME: i32 = 45;
pub const EFF_GET_VENDOR_STRING: i32 = 47;
pub const EFF_GET_PRODUCT_STRING: i32 = 48;
pub const EFF_GET_VENDOR_VERSION: i32 = 49;
pub const EFF_GET_VST_VERSION: i32 = 58;

pub type HostCallback = unsafe extern "C" fn(
    effect: *mut AEffect,
    opcode: i32,
    index: i32,
    value: isize,
    ptr: *mut c_void,
    opt: f32,
) -> isize;

type DispatcherProc = unsafe extern "C" fn(
    effect: *mut AEffect,
    opcode: i32,
    index: i32,
    value: isize,
    ptr: *mut c_void,
    opt: f32,
) -> isize;

type ProcessProc = unsafe extern "C" fn(
    effect: *mut AEffect,
    inputs: *const *const f32,
    outputs: *const *mut f32,
    sample_frames: i32,
);

type ProcessDoubleProc = unsafe extern "C" fn(
    effect: *mut AEffect,
    inputs: *const *const f64,
    outputs: *const *mut f64,
    sample_frames: i32,
);

type SetParameterProc = unsafe extern "C" fn(effect: *mut AEffect, index: i32, value: f32);
type GetParameterProc = unsafe extern "C" fn(effect: *mut AEffect, index: i32) -> f32;

/// Steinberg VST 2.4 `AEffect` (x86_64 MSVC C ABI, toplam 192 bayt).
#[repr(C)]
pub struct AEffect {
    pub magic: i32,
    pub dispatcher: DispatcherProc,
    pub process: ProcessProc,
    pub set_parameter: SetParameterProc,
    pub get_parameter: GetParameterProc,
    pub num_programs: i32,
    pub num_params: i32,
    pub num_inputs: i32,
    pub num_outputs: i32,
    pub flags: i32,
    pub resvd1: isize,
    pub resvd2: isize,
    pub initial_delay: i32,
    pub real_qualities: i32,
    pub off_qualities: i32,
    pub io_ratio: f32,
    pub object: *mut c_void,
    pub user: *mut c_void,
    pub unique_id: i32,
    pub version: i32,
    pub process_replacing: ProcessProc,
    pub process_double_replacing: Option<ProcessDoubleProc>,
    pub future: [u8; 56],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mod {
    Kapali,
    Aktif(Guc),
}

pub(crate) fn param_to_mod(p: f32) -> Mod {
    let v = p.clamp(0.0, 1.0);
    if v < 0.125 {
        Mod::Kapali
    } else if v < 0.375 {
        Mod::Aktif(Guc::Hafif)
    } else if v < 0.625 {
        Mod::Aktif(Guc::Orta)
    } else if v < 0.875 {
        Mod::Aktif(Guc::Otomatik)
    } else {
        Mod::Aktif(Guc::Tam)
    }
}

fn mod_display(m: Mod) -> &'static str {
    match m {
        Mod::Kapali => "Kapali",
        Mod::Aktif(Guc::Hafif) => "Hafif",
        Mod::Aktif(Guc::Orta) => "Orta",
        Mod::Aktif(Guc::Otomatik) => "Otomatik",
        Mod::Aktif(Guc::Tam) => "Tam",
    }
}

fn rms_db(x: &[f32]) -> f32 {
    let rms = (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt();
    (20.0 * rms.log10()).max(-120.0)
}

unsafe fn copy_cstr(dst: *mut c_void, text: &str, max_bytes: usize) {
    if dst.is_null() || max_bytes == 0 {
        return;
    }
    let out = dst as *mut c_char;
    let bytes = text.as_bytes();
    let n = bytes.len().min(max_bytes - 1);
    for i in 0..n {
        *out.add(i) = bytes[i] as c_char;
    }
    *out.add(n) = 0;
}

struct VstState {
    denoiser: Option<Denoiser>,
    auto: AutoGuc,
    param_guc: f32,
    sample_rate: f32,
    in_fifo: VecDeque<f32>,
    out_fifo: VecDeque<f32>,
    hop_in: [f32; HOP],
    hop_out: [f32; HOP],
}

impl VstState {
    fn new() -> Self {
        let param_guc = 0.75; // Otomatik
        let denoiser = Denoiser::new(30.0).ok();
        Self {
            denoiser,
            auto: AutoGuc::new(),
            param_guc,
            sample_rate: 48_000.0,
            in_fifo: VecDeque::with_capacity(FIFO_KAPASITE),
            out_fifo: VecDeque::with_capacity(FIFO_KAPASITE),
            hop_in: [0.0; HOP],
            hop_out: [0.0; HOP],
        }
    }

    fn reset_fifos(&mut self) {
        self.in_fifo.clear();
        self.out_fifo.clear();
    }

    fn set_param(&mut self, value: f32) {
        self.param_guc = value.clamp(0.0, 1.0);
        if let (Mod::Aktif(g), Some(d)) = (param_to_mod(self.param_guc), self.denoiser.as_mut()) {
            if let Some(db) = g.atten_db() {
                d.set_atten(db);
            }
        }
    }

    fn process_one_hop(&mut self, guc: Guc) {
        if let Some(d) = self.denoiser.as_mut() {
            if let Some(db) = guc.atten_db() {
                d.set_atten(db);
            }
            let lsnr = d.process_hop(&self.hop_in, &mut self.hop_out);
            if guc == Guc::Otomatik {
                let db = self.auto.update(lsnr, rms_db(&self.hop_in));
                d.set_atten(db);
            }
        } else {
            self.hop_out.copy_from_slice(&self.hop_in);
        }
    }
}

unsafe fn copy_bypass(in0: *const f32, in1: *const f32, out0: *mut f32, out1: *mut f32, frames: usize) {
    if !in0.is_null() && !out0.is_null() && in0 != out0 {
        std::ptr::copy(in0, out0, frames);
    }
    if !in1.is_null() && !out1.is_null() && in1 != out1 {
        std::ptr::copy(in1, out1, frames);
    }
}

unsafe extern "C" fn dispatcher(
    effect: *mut AEffect,
    opcode: i32,
    index: i32,
    value: isize,
    ptr: *mut c_void,
    opt: f32,
) -> isize {
    if effect.is_null() {
        return 0;
    }
    if opcode == EFF_CLOSE {
        let obj = (*effect).object as *mut VstState;
        if !obj.is_null() {
            drop(Box::from_raw(obj));
            (*effect).object = std::ptr::null_mut();
        }
        drop(Box::from_raw(effect));
        return 0;
    }
    let state_ptr = (*effect).object as *mut VstState;
    if state_ptr.is_null() {
        return 0;
    }
    let state = &mut *state_ptr;
    match opcode {
        EFF_OPEN => 0,
        EFF_GET_PROGRAM => 0,
        EFF_GET_PROGRAM_NAME => {
            copy_cstr(ptr, "Varsayilan", 24);
            0
        }
        EFF_GET_PARAM_LABEL => {
            if index == 0 {
                copy_cstr(ptr, "", 8);
            }
            0
        }
        EFF_GET_PARAM_DISPLAY => {
            if index == 0 {
                copy_cstr(ptr, mod_display(param_to_mod(state.param_guc)), 24);
            }
            0
        }
        EFF_GET_PARAM_NAME => {
            if index == 0 {
                copy_cstr(ptr, "Guc", 24);
            }
            0
        }
        EFF_SET_SAMPLE_RATE => {
            state.sample_rate = opt;
            state.reset_fifos();
            0
        }
        EFF_SET_BLOCK_SIZE => {
            state.reset_fifos();
            0
        }
        EFF_MAINS_CHANGED => {
            if value == 0 || value == 1 {
                state.reset_fifos();
            }
            0
        }
        EFF_GET_PLUG_CATEGORY => 1, // kPlugCategEffect
        EFF_GET_EFFECT_NAME => {
            copy_cstr(ptr, "TemizSes", 32);
            1
        }
        EFF_GET_VENDOR_STRING => {
            copy_cstr(ptr, "TemizSes", 64);
            1
        }
        EFF_GET_PRODUCT_STRING => {
            copy_cstr(ptr, "TemizSes DFN3", 64);
            1
        }
        EFF_GET_VENDOR_VERSION => PLUGIN_VERSION as isize,
        EFF_GET_VST_VERSION => 2400,
        _ => 0,
    }
}

unsafe extern "C" fn set_parameter(effect: *mut AEffect, index: i32, value: f32) {
    if effect.is_null() || index != 0 {
        return;
    }
    let state_ptr = (*effect).object as *mut VstState;
    if !state_ptr.is_null() {
        (*state_ptr).set_param(value);
    }
}

unsafe extern "C" fn get_parameter(effect: *mut AEffect, index: i32) -> f32 {
    if effect.is_null() || index != 0 {
        return 0.0;
    }
    let state_ptr = (*effect).object as *mut VstState;
    if !state_ptr.is_null() {
        (*state_ptr).param_guc
    } else {
        0.0
    }
}

unsafe extern "C" fn process_noop(
    _effect: *mut AEffect,
    _inputs: *const *const f32,
    _outputs: *const *mut f32,
    _sample_frames: i32,
) {
}

unsafe extern "C" fn process_replacing(
    effect: *mut AEffect,
    inputs: *const *const f32,
    outputs: *const *mut f32,
    sample_frames: i32,
) {
    if effect.is_null() || inputs.is_null() || outputs.is_null() || sample_frames <= 0 {
        return;
    }
    let frames = sample_frames as usize;
    let in0 = *inputs.add(0);
    let in1 = *inputs.add(1);
    let out0 = *outputs.add(0);
    let out1 = *outputs.add(1);
    if in0.is_null() || out0.is_null() {
        return;
    }
    let res = catch_unwind(AssertUnwindSafe(|| {
        let state_ptr = (*effect).object as *mut VstState;
        if state_ptr.is_null() {
            copy_bypass(in0, in1, out0, out1, frames);
            return;
        }
        let state = &mut *state_ptr;
        let mod_ = param_to_mod(state.param_guc);
        let guc = match mod_ {
            Mod::Kapali => {
                copy_bypass(in0, in1, out0, out1, frames);
                return;
            }
            Mod::Aktif(g) => g,
        };
        if (state.sample_rate - 48_000.0).abs() > 1.0 || state.denoiser.is_none() {
            copy_bypass(in0, in1, out0, out1, frames);
            return;
        }

        // Hızlı yol: 0 ek FIFO gecikmesi (480'in katı blok boyutu ve boş FIFO).
        if frames % HOP == 0 && state.in_fifo.is_empty() && state.out_fifo.is_empty() {
            for offset in (0..frames).step_by(HOP) {
                for i in 0..HOP {
                    let s0 = *in0.add(offset + i);
                    state.hop_in[i] = if !in1.is_null() {
                        0.5 * (s0 + *in1.add(offset + i))
                    } else {
                        s0
                    };
                }
                state.process_one_hop(guc);
                for i in 0..HOP {
                    let y = state.hop_out[i];
                    *out0.add(offset + i) = y;
                    if !out1.is_null() {
                        *out1.add(offset + i) = y;
                    }
                }
            }
            return;
        }

        // Genel yol: 480 dışı blok boyutları için önceden ayrılmış FIFO.
        for i in 0..frames {
            let s0 = *in0.add(i);
            let m = if !in1.is_null() {
                0.5 * (s0 + *in1.add(i))
            } else {
                s0
            };
            if state.in_fifo.len() < FIFO_KAPASITE {
                state.in_fifo.push_back(m);
            }
        }
        while state.in_fifo.len() >= HOP {
            for i in 0..HOP {
                state.hop_in[i] = state.in_fifo.pop_front().unwrap_or(0.0);
            }
            state.process_one_hop(guc);
            for i in 0..HOP {
                if state.out_fifo.len() < FIFO_KAPASITE {
                    state.out_fifo.push_back(state.hop_out[i]);
                }
            }
        }
        for i in 0..frames {
            let y = state.out_fifo.pop_front().unwrap_or(0.0);
            *out0.add(i) = y;
            if !out1.is_null() {
                *out1.add(i) = y;
            }
        }
    }));
    if res.is_err() {
        copy_bypass(in0, in1, out0, out1, frames);
    }
}

#[no_mangle]
pub extern "C" fn VSTPluginMain(_host_callback: Option<HostCallback>) -> *mut AEffect {
    let state = Box::new(VstState::new());
    let initial_delay = state
        .denoiser
        .as_ref()
        .map_or(1440, |d| d.gecikme_ornek() as i32);
    let effect = Box::new(AEffect {
        magic: VST_MAGIC,
        dispatcher,
        process: process_noop,
        set_parameter,
        get_parameter,
        num_programs: 1,
        num_params: 1,
        num_inputs: 2,
        num_outputs: 2,
        flags: EFF_FLAGS_CAN_REPLACING,
        resvd1: 0,
        resvd2: 0,
        initial_delay,
        real_qualities: 0,
        off_qualities: 0,
        io_ratio: 1.0,
        object: Box::into_raw(state) as *mut c_void,
        user: std::ptr::null_mut(),
        unique_id: UNIQUE_ID,
        version: PLUGIN_VERSION,
        process_replacing,
        process_double_replacing: None,
        future: [0u8; 56],
    });
    Box::into_raw(effect)
}
