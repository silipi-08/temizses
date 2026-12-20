//! Otomatik güç: DFN yerel SNR'ından konuşma-dışı hop'ları ayırır, giriş
//! gürültü tabanına göre attenuation limitini (30..=100 dB) yumuşatarak sürer.

// Aşağıdaki değerler başlangıç değerleridir; oyun kaydıyla ayarlanacak.
const HOP_S: f32 = 0.01;
const KONUSMA_ESIGI_DB: f32 = 5.0; // lsnr bunun altı = konuşma değil
const TABAN_SESSIZ_DB: f32 = -62.0; // bu ve altı -> MIN_ATTEN
const TABAN_GURULTULU_DB: f32 = -50.0; // bu ve üstü -> MAX_ATTEN
const MIN_ATTEN: f32 = 30.0;
const MAX_ATTEN: f32 = 100.0;
const TABAN_TAU_YUKARI_S: f32 = 0.1; // taban yükselirken (gürültü artıyor)
const TABAN_TAU_ASAGI_S: f32 = 1.0; // taban alçalırken
// Kısa tıklamaları (klavye vb.) eler; 0.5 s pencere. Başlangıç değeri, Task 7'de ayarlanacak.
const MEDYAN_PENCERE: usize = 51;
const CIKIS_TAU_YUKARI_S: f32 = 0.5;
const CIKIS_TAU_ASAGI_S: f32 = 4.0;

fn katsayi(tau_s: f32) -> f32 {
    1.0 - (-HOP_S / tau_s).exp()
}

pub struct AutoGuc {
    halka: [f32; MEDYAN_PENCERE],
    halka_sayi: usize,
    halka_yaz: usize,
    taban_db: Option<f32>,
    cikis: f32,
    a_taban_yukari: f32,
    a_taban_asagi: f32,
    a_cikis_yukari: f32,
    a_cikis_asagi: f32,
}

impl AutoGuc {
    pub fn new() -> AutoGuc {
        AutoGuc {
            halka: [0.0; MEDYAN_PENCERE],
            halka_sayi: 0,
            halka_yaz: 0,
            taban_db: None,
            cikis: MIN_ATTEN,
            a_taban_yukari: katsayi(TABAN_TAU_YUKARI_S),
            a_taban_asagi: katsayi(TABAN_TAU_ASAGI_S),
            a_cikis_yukari: katsayi(CIKIS_TAU_YUKARI_S),
            a_cikis_asagi: katsayi(CIKIS_TAU_ASAGI_S),
        }
    }

    /// Bir hop için çağır; sonraki hop'un attenuation limitini (dB) döndürür.
    pub fn update(&mut self, lsnr_db: f32, giris_rms_db: f32) -> f32 {
        // Sözleşme: çıktı her zaman 30..=100. NaN/-inf RMS -120 dB'ye, +inf RMS 20 dB'ye çekilir;
        // NaN lsnr'li hop'un tabana katkısı yok sayılır (konuşma gibi muamele).
        let giris_rms_db = if giris_rms_db.is_nan() { -120.0 } else { giris_rms_db.clamp(-120.0, 20.0) };
        if lsnr_db < KONUSMA_ESIGI_DB {
            self.halka[self.halka_yaz] = giris_rms_db;
            self.halka_yaz = (self.halka_yaz + 1) % MEDYAN_PENCERE;
            self.halka_sayi = (self.halka_sayi + 1).min(MEDYAN_PENCERE);
            let mut kopya = [0.0f32; MEDYAN_PENCERE];
            kopya[..self.halka_sayi].copy_from_slice(&self.halka[..self.halka_sayi]);
            let dilim = &mut kopya[..self.halka_sayi];
            dilim.sort_unstable_by(|a, b| a.total_cmp(b));
            let medyan = dilim[self.halka_sayi / 2];
            self.taban_db = Some(match self.taban_db {
                None => medyan,
                Some(t) => {
                    let a = if medyan > t { self.a_taban_yukari } else { self.a_taban_asagi };
                    t + a * (medyan - t)
                }
            });
        }
        let hedef = match self.taban_db {
            None => MIN_ATTEN,
            Some(t) => {
                let oran = (t - TABAN_SESSIZ_DB) / (TABAN_GURULTULU_DB - TABAN_SESSIZ_DB);
                MIN_ATTEN + oran.clamp(0.0, 1.0) * (MAX_ATTEN - MIN_ATTEN)
            }
        };
        let a = if hedef > self.cikis { self.a_cikis_yukari } else { self.a_cikis_asagi };
        self.cikis = (self.cikis + a * (hedef - self.cikis)).clamp(MIN_ATTEN, MAX_ATTEN);
        self.cikis
    }
}

impl Default for AutoGuc {
    fn default() -> Self {
        Self::new()
    }
}
