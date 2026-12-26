use anyhow::{anyhow, Result};
use df::tract::{DfParams, DfTract, ReduceMask, RuntimeParams};
use ndarray::{ArrayView2, ArrayViewMut2};

/// Bir hop = 10 ms @ 48 kHz.
pub const HOP: usize = 480;

// deep-filter.exe CLI varsayılanları (enhance_wav.rs): kütüphane varsayılanlarından farklıdır.
const MIN_DB_THRESH: f32 = -15.0;
const MAX_DB_ERB_THRESH: f32 = 35.0;
const MAX_DB_DF_THRESH: f32 = 35.0;
const REDUCE_MASK: ReduceMask = ReduceMask::MAX;

// Konuşma yokken eşik yükselir (klavye sızıntısı); konuşurken yükselirse kısa kelimeler yutulur.
const SUSKUN_MIN_DB_THRESH: f32 = 0.0;
/// Son 5 hop'un en az 3'ünde SNR bunun üstündeyse konuşma var; tek tuş vuruşu yetmez.
const KONUSMA_LSNR: f32 = 5.0;
/// Son konuşmadan sonra eşiğin düşük kaldığı süre (hop): 1,2 sn.
const TUTMA: usize = 120;

/// DeepFilterNet3 sarmalayıcısı (CPU, tract). Tek kanal, 48 kHz, 480 örneklik hop.
pub struct Denoiser {
    df: DfTract,
    hata_bildirildi: bool,
    /// Son 5 hop'un konuşma bitleri.
    gecmis: u8,
    /// Konuşma sayılacak kalan hop.
    kalan: usize,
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
        Ok(Denoiser { df, hata_bildirildi: false, gecmis: 0, kalan: TUTMA })
    }

    /// Bir hop işler; DFN'in yerel SNR değerini (dB) döndürür.
    /// Model hatası ses yolunu düşürmesin diye hatada çıkışı girişle doldurur ve -15 döner.
    pub fn process_hop(&mut self, input: &[f32; HOP], out: &mut [f32; HOP]) -> f32 {
        let noisy = ArrayView2::from_shape((1, HOP), input).expect("şekil");
        let enh = ArrayViewMut2::from_shape((1, HOP), out).expect("şekil");
        match self.df.process(noisy, enh) {
            Ok(lsnr) => {
                self.esik_guncelle(lsnr);
                lsnr
            }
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

    /// Sonraki hop'un susturma eşiğini konuşma olup olmadığına göre seçer.
    fn esik_guncelle(&mut self, lsnr: f32) {
        self.gecmis = (self.gecmis << 1 | (lsnr > KONUSMA_LSNR) as u8) & 0b1_1111;
        self.kalan = if self.gecmis.count_ones() >= 3 { TUTMA } else { self.kalan.saturating_sub(1) };
        self.df.min_db_thresh = if self.kalan > 0 { MIN_DB_THRESH } else { SUSKUN_MIN_DB_THRESH };
    }

    /// Modelin değişmez algoritmik gecikmesi (örnek): STFT (fft - hop) + bakış ileri * hop.
    pub fn gecikme_ornek(&self) -> usize {
        self.df.fft_size - self.df.hop_size + self.df.lookahead * self.df.hop_size
    }

    pub fn set_atten(&mut self, db: f32) {
        self.df.set_atten_lim(db);
    }
}
