use anyhow::{anyhow, Result};
use df::tract::{DfParams, DfTract, ReduceMask, RuntimeParams};
use ndarray::{ArrayView2, ArrayViewMut2};

/// Bir hop = 10 ms @ 48 kHz.
pub const HOP: usize = 480;

// deep-filter.exe CLI varsayılanları (enhance_wav.rs): kütüphane varsayılanlarından farklıdır.
// MIN_DB_THRESH hariç (CLI -15): 0, modelin "yalnız gürültü" dediği kareleri susturur; klavye sızıntısı için.
const MIN_DB_THRESH: f32 = 0.0;
const MAX_DB_ERB_THRESH: f32 = 35.0;
const MAX_DB_DF_THRESH: f32 = 35.0;
const REDUCE_MASK: ReduceMask = ReduceMask::MAX;

/// DeepFilterNet3 sarmalayıcısı (CPU, tract). Tek kanal, 48 kHz, 480 örneklik hop.
pub struct Denoiser {
    df: DfTract,
    hata_bildirildi: bool,
}

impl Denoiser {
    pub fn new(atten_db: f32) -> Result<Denoiser> {
        let rp = RuntimeParams::default_with_ch(1)
            .with_atten_lim(atten_db)
            .with_thresholds(MIN_DB_THRESH, MAX_DB_ERB_THRESH, MAX_DB_DF_THRESH)
            .with_mask_reduce(REDUCE_MASK);
        let df = DfTract::new(DfParams::default(), &rp)?;
        if df.hop_size != HOP || df.sr != 48_000 {
            return Err(anyhow!("beklenmeyen model: hop {} sr {}", df.hop_size, df.sr));
        }
        Ok(Denoiser { df, hata_bildirildi: false })
    }

    /// Bir hop işler; DFN'in yerel SNR değerini (dB) döndürür.
    /// Model hatası ses yolunu düşürmesin diye hatada çıkışı girişle doldurur ve -15 döner.
    pub fn process_hop(&mut self, input: &[f32; HOP], out: &mut [f32; HOP]) -> f32 {
        let noisy = ArrayView2::from_shape((1, HOP), input).expect("şekil");
        let enh = ArrayViewMut2::from_shape((1, HOP), out).expect("şekil");
        match self.df.process(noisy, enh) {
            Ok(lsnr) => lsnr,
            Err(e) => {
                if !self.hata_bildirildi {
                    self.hata_bildirildi = true;
                    eprintln!("DeepFilterNet hatası (giriş aynen geçiriliyor): {e:#}");
                }
                out.copy_from_slice(input);
                -15.0
            }
        }
    }

    /// Modelin değişmez algoritmik gecikmesi (örnek): STFT (fft - hop) + bakış ileri * hop.
    pub fn gecikme_ornek(&self) -> usize {
        self.df.fft_size - self.df.hop_size + self.df.lookahead * self.df.hop_size
    }

    pub fn set_atten(&mut self, db: f32) {
        self.df.set_atten_lim(db);
    }
}
