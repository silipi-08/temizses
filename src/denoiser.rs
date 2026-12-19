use anyhow::{anyhow, Result};
use df::tract::{DfParams, DfTract, RuntimeParams};
use ndarray::{ArrayView2, ArrayViewMut2};

/// Bir hop = 10 ms @ 48 kHz.
pub const HOP: usize = 480;

/// DeepFilterNet3 sarmalayıcısı (CPU, tract). Tek kanal, 48 kHz, 480 örneklik hop.
pub struct Denoiser {
    df: DfTract,
}

impl Denoiser {
    pub fn new(atten_db: f32) -> Result<Denoiser> {
        let rp = RuntimeParams::default_with_ch(1).with_atten_lim(atten_db);
        let df = DfTract::new(DfParams::default(), &rp)?;
        if df.hop_size != HOP || df.sr != 48_000 {
            return Err(anyhow!("beklenmeyen model: hop {} sr {}", df.hop_size, df.sr));
        }
        Ok(Denoiser { df })
    }

    /// Bir hop işler; DFN'in yerel SNR değerini (dB) döndürür.
    /// Model hatası ses yolunu düşürmesin diye hatada çıkışı girişle doldurur ve -15 döner.
    pub fn process_hop(&mut self, input: &[f32; HOP], out: &mut [f32; HOP]) -> f32 {
        let noisy = ArrayView2::from_shape((1, HOP), input).expect("şekil");
        let enh = ArrayViewMut2::from_shape((1, HOP), out).expect("şekil");
        match self.df.process(noisy, enh) {
            Ok(lsnr) => lsnr,
            Err(_) => {
                out.copy_from_slice(input);
                -15.0
            }
        }
    }

    pub fn set_atten(&mut self, db: f32) {
        self.df.set_atten_lim(db);
    }
}
