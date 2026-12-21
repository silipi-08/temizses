use std::f32::consts::PI;
use std::ffi::c_void;
use std::mem::size_of;
use temizses::denoiser::HOP;
use temizses::vst2::{
    AEffect, VSTPluginMain, EFF_CLOSE, EFF_FLAGS_CAN_REPLACING, EFF_GET_EFFECT_NAME,
    EFF_GET_PARAM_DISPLAY, EFF_GET_PARAM_NAME, EFF_GET_VST_VERSION, EFF_MAINS_CHANGED, EFF_OPEN,
    EFF_SET_BLOCK_SIZE, EFF_SET_SAMPLE_RATE, VST_MAGIC,
};
use temizses::Denoiser;

fn cstr_from_buf(buf: &[u8]) -> String {
    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    String::from_utf8_lossy(&buf[..end]).into_owned()
}

fn synthetic_signal(len: usize) -> Vec<f32> {
    (0..len)
        .map(|i| {
            let t = i as f32 / 48_000.0;
            0.25 * (2.0 * PI * 440.0 * t).sin() + 0.05 * (2.0 * PI * 3200.0 * t).sin()
        })
        .collect()
}

#[test]
fn vst2_alanlar_ve_abi_boyutu() {
    assert_eq!(size_of::<AEffect>(), 192);
    unsafe {
        let eff = VSTPluginMain(None);
        assert!(!eff.is_null());
        assert_eq!((*eff).magic, VST_MAGIC);
        assert_eq!((*eff).initial_delay, 1440);
        assert_eq!((*eff).num_inputs, 2);
        assert_eq!((*eff).num_outputs, 2);
        assert_eq!((*eff).num_params, 1);
        assert_ne!((*eff).flags & EFF_FLAGS_CAN_REPLACING, 0);

        let mut buf = [0u8; 64];
        ((*eff).dispatcher)(eff, EFF_GET_EFFECT_NAME, 0, 0, buf.as_mut_ptr() as *mut c_void, 0.0);
        assert_eq!(cstr_from_buf(&buf), "TemizSes");
        buf.fill(0);
        ((*eff).dispatcher)(eff, EFF_GET_PARAM_NAME, 0, 0, buf.as_mut_ptr() as *mut c_void, 0.0);
        assert_eq!(cstr_from_buf(&buf), "Guc");
        buf.fill(0);
        ((*eff).dispatcher)(eff, EFF_GET_PARAM_DISPLAY, 0, 0, buf.as_mut_ptr() as *mut c_void, 0.0);
        assert_eq!(cstr_from_buf(&buf), "Otomatik");
        assert_eq!(((*eff).dispatcher)(eff, EFF_GET_VST_VERSION, 0, 0, std::ptr::null_mut(), 0.0), 2400);

        ((*eff).dispatcher)(eff, EFF_CLOSE, 0, 0, std::ptr::null_mut(), 0.0);
    }
}

#[test]
fn vst2_tam_mod_denoiser_ile_eslesir_ve_bypass() {
    let n = 10 * HOP;
    let sig = synthetic_signal(n);

    // Doğrudan Denoiser referansı
    let mut ref_d = Denoiser::new(100.0).expect("Denoiser");
    let mut ref_out = vec![0.0f32; n];
    for h in 0..10 {
        let mut inp = [0.0f32; HOP];
        let mut out = [0.0f32; HOP];
        inp.copy_from_slice(&sig[h * HOP..(h + 1) * HOP]);
        ref_d.process_hop(&inp, &mut out);
        ref_out[h * HOP..(h + 1) * HOP].copy_from_slice(&out);
    }

    unsafe {
        let eff = VSTPluginMain(None);
        ((*eff).dispatcher)(eff, EFF_OPEN, 0, 0, std::ptr::null_mut(), 0.0);
        ((*eff).dispatcher)(eff, EFF_SET_SAMPLE_RATE, 0, 0, std::ptr::null_mut(), 48_000.0);
        ((*eff).dispatcher)(eff, EFF_SET_BLOCK_SIZE, 0, HOP as isize, std::ptr::null_mut(), 0.0);
        ((*eff).dispatcher)(eff, EFF_MAINS_CHANGED, 0, 1, std::ptr::null_mut(), 0.0);

        // Tam = 1.0
        ((*eff).set_parameter)(eff, 0, 1.0);
        assert_eq!(((*eff).get_parameter)(eff, 0), 1.0);
        let mut out_l = vec![0.0f32; n];
        let mut out_r = vec![0.0f32; n];
        for h in 0..10 {
            let off = h * HOP;
            let ins = [sig[off..].as_ptr(), sig[off..].as_ptr()];
            let outs = [out_l[off..].as_mut_ptr(), out_r[off..].as_mut_ptr()];
            ((*eff).process_replacing)(eff, ins.as_ptr(), outs.as_ptr(), HOP as i32);
        }
        let max_diff = out_l
            .iter()
            .zip(ref_out.iter())
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert!(max_diff < 1e-6, "max_diff={max_diff}");
        assert_eq!(out_l, out_r);

        // Bypass = 0.0
        ((*eff).set_parameter)(eff, 0, 0.0);
        let mut by_l = vec![0.0f32; HOP];
        let mut by_r = vec![0.0f32; HOP];
        let ins = [sig.as_ptr(), sig.as_ptr()];
        let outs = [by_l.as_mut_ptr(), by_r.as_mut_ptr()];
        ((*eff).process_replacing)(eff, ins.as_ptr(), outs.as_ptr(), HOP as i32);
        assert_eq!(&by_l[..], &sig[..HOP]);
        assert_eq!(&by_r[..], &sig[..HOP]);

        ((*eff).dispatcher)(eff, EFF_CLOSE, 0, 0, std::ptr::null_mut(), 0.0);
    }
}

#[test]
fn vst2_480_disi_blok_boyutu_256() {
    let block = 256usize;
    let blocks = 20usize;
    let sig = synthetic_signal(block * blocks);
    let mut out_l = vec![0.0f32; block * blocks];
    let mut out_r = vec![0.0f32; block * blocks];
    unsafe {
        let eff = VSTPluginMain(None);
        ((*eff).dispatcher)(eff, EFF_OPEN, 0, 0, std::ptr::null_mut(), 0.0);
        ((*eff).dispatcher)(eff, EFF_SET_SAMPLE_RATE, 0, 0, std::ptr::null_mut(), 48_000.0);
        ((*eff).dispatcher)(eff, EFF_SET_BLOCK_SIZE, 0, block as isize, std::ptr::null_mut(), 0.0);
        ((*eff).dispatcher)(eff, EFF_MAINS_CHANGED, 0, 1, std::ptr::null_mut(), 0.0);
        ((*eff).set_parameter)(eff, 0, 1.0);

        for b in 0..blocks {
            let off = b * block;
            let ins = [sig[off..].as_ptr(), sig[off..].as_ptr()];
            let outs = [out_l[off..].as_mut_ptr(), out_r[off..].as_mut_ptr()];
            ((*eff).process_replacing)(eff, ins.as_ptr(), outs.as_ptr(), block as i32);
        }
        ((*eff).dispatcher)(eff, EFF_CLOSE, 0, 0, std::ptr::null_mut(), 0.0);
    }
    let energy: f32 = out_l.iter().map(|v| v * v).sum();
    assert!(energy > 0.1, "FIFO cikisi bos/cok dusuk: energy={energy}");
}
