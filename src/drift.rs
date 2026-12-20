//! Mikrofon (işleme) ve CABLE (render) saatleri arasındaki kaymayı emen halka tamponu.
//!
//! Doluluk `hedef + tolerans` üstündeyse her 100 çekilen örnekte bir örnek atlanır,
//! `hedef - tolerans` altındaysa her 100 çekilen örnekte bir örnek tekrarlanır.
//! `push`/`pull` bellek ayırmaz.

#[derive(Clone, Copy, PartialEq)]
enum Duzeltme {
    Yok,
    At,
    Tekrarla,
}

pub struct DriftBuffer {
    buf: Vec<f32>,
    oku: usize,
    dolu: usize,
    hedef: usize,
    tolerans: usize,
    hazirlaniyor: bool,
    duzeltme: Duzeltme,
    sayac: usize,
    son: f32,
    eksik: u64,
}

impl DriftBuffer {
    pub fn new(hedef: usize, tolerans: usize) -> Self {
        let kapasite = (2 * (hedef + tolerans)).max(1);
        Self {
            buf: vec![0.0; kapasite],
            oku: 0,
            dolu: 0,
            hedef,
            tolerans,
            hazirlaniyor: true,
            duzeltme: Duzeltme::Yok,
            sayac: 0,
            son: 0.0,
            eksik: 0,
        }
    }

    pub fn push(&mut self, s: &[f32]) {
        let kap = self.buf.len();
        // Kapasiteyi aşan girdinin yalnız son `kap` örneği anlamlı.
        let s = &s[s.len().saturating_sub(kap)..];
        let tasan = (self.dolu + s.len()).saturating_sub(kap);
        self.oku = (self.oku + tasan) % kap;
        self.dolu -= tasan;
        let mut yaz = (self.oku + self.dolu) % kap;
        for &x in s {
            self.buf[yaz] = x;
            yaz = (yaz + 1) % kap;
        }
        self.dolu += s.len();
    }

    pub fn pull(&mut self, out: &mut [f32]) {
        let kap = self.buf.len();
        let out_len = out.len();
        // Düzeltme yönü çekme başına bir kez, histerezis ile güncellenir:
        // tolerans aşılınca hedefe dönene kadar sürer.
        let mut mod_ = None;
        for (i, o) in out.iter_mut().enumerate() {
            if self.hazirlaniyor {
                if self.dolu >= self.hedef && self.dolu > 0 {
                    self.hazirlaniyor = false;
                } else {
                    *o = 0.0;
                    self.eksik += 1;
                    continue;
                }
            }
            let yon = *mod_.get_or_insert_with(|| {
                if self.dolu > self.hedef + self.tolerans {
                    self.duzeltme = Duzeltme::At;
                } else if self.dolu < self.hedef.saturating_sub(self.tolerans) || self.dolu <= out_len {
                    // alt sinirin altinda ya da bu cekme tamponu bosaltacaksa (sinirda 480 vs 481)
                    self.duzeltme = Duzeltme::Tekrarla;
                } else if (self.duzeltme == Duzeltme::At && self.dolu <= self.hedef)
                    || (self.duzeltme == Duzeltme::Tekrarla && self.dolu >= self.hedef)
                {
                    self.duzeltme = Duzeltme::Yok;
                }
                self.duzeltme
            });
            self.sayac += 1;
            let mut tekrar = false;
            if self.sayac == 100 {
                self.sayac = 0;
                if yon == Duzeltme::At && self.dolu > 1 {
                    self.oku = (self.oku + 1) % kap;
                    self.dolu -= 1;
                } else if yon == Duzeltme::Tekrarla && self.dolu > 0 {
                    tekrar = true;
                }
            }
            if tekrar {
                *o = self.son;
            } else if self.dolu > 0 {
                *o = self.buf[self.oku];
                self.son = *o;
                self.oku = (self.oku + 1) % kap;
                self.dolu -= 1;
            } else {
                // gerçek boşalma: kalanı sustur, yeniden hazırlan
                for r in &mut out[i..] {
                    *r = 0.0;
                }
                self.eksik += (out.len() - i) as u64;
                self.hazirlaniyor = true;
                self.duzeltme = Duzeltme::Yok;
                self.sayac = 0;
                return;
            }
        }
    }

    pub fn doluluk(&self) -> usize {
        self.dolu
    }

    /// Şimdiye dek sessizlikle doldurulan örnek sayısı (hazırlanma + boşalma).
    pub fn eksik_sayisi(&self) -> u64 {
        self.eksik
    }
}
