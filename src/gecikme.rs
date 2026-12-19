//! İç uçtan uca gecikme ölçümü (yalnız `TEMIZSES_IZLE` açıkken).
//!
//! Çıkış geri çağrısı, DriftBuffer'ın başındaki örneğin kaçıncı itilen örnek olduğunu bilir
//! (`itilen - doluluk`). O örnek, DFN gecikmesi kadar önceki bir giriş örneğinden türer; girişin
//! o örneği yakalama anı da yakalama geri çağrılarının sakladığı (örnek no, yakalama anı)
//! çiftinden çıkarılır. Geri çağrılarda yalnız atomik işlem yapılır; bellek ayrılmaz.

use cpal::{InputStreamTimestamp, OutputStreamTimestamp, StreamInstant};
use std::sync::atomic::{fence, AtomicI64, AtomicU64, Ordering::*};
use std::sync::Mutex;

/// Tek bir ölçümün ham girdileri (saniye / örnek cinsinden).
#[derive(Debug, Clone, Copy)]
pub struct Girdi {
    /// DriftBuffer'a şimdiye dek itilen toplam örnek (çıkış hızında).
    pub itilen: u64,
    /// Çekmeden önce DriftBuffer doluluğu.
    pub doluluk: usize,
    pub cikis_hz: f64,
    pub giris_hz: f64,
    /// Değişmez gecikmeler: DFN algoritmik gecikmesi + yeniden örnekleyici gecikmeleri (s).
    pub sabit_s: f64,
    /// Son yakalama paketinin ilk çerçevesinin sıra numarası ve yakalanma anı (s, ortak tabana göre).
    pub idx_ilk: u64,
    pub cap_ilk_s: f64,
    /// Son paketin geri çağrı anı - yakalama anı (ilk çerçeve için).
    pub a_ham_s: f64,
    /// Çıkış geri çağrısı ve çalma anları (s, aynı tabana göre).
    pub cb_s: f64,
    pub play_s: f64,
}

/// Gecikme parçaları (ms). `kuyruk` = toplam - diğerleri: aktarım kuyruğu, hop birikimi, işlem süresi.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Parcalar {
    pub toplam: f64,
    pub yakalama: f64,
    pub kuyruk: f64,
    pub dfn: f64,
    pub drift: f64,
    pub cikis: f64,
}

/// Çalınacak ilk örnek için (çalma anı - yakalanma anı) ve parçaları. Tutarsız girdide `None`.
pub fn hesapla(g: &Girdi) -> Option<Parcalar> {
    let m = g.itilen.checked_sub(g.doluluk as u64)? as f64;
    let kaynak_idx = (m / g.cikis_hz - g.sabit_s) * g.giris_hz;
    let cap_s = g.cap_ilk_s + (kaynak_idx - g.idx_ilk as f64) / g.giris_hz;
    let toplam = g.play_s - cap_s;
    if !(0.0..5.0).contains(&toplam) {
        return None;
    }
    // Sürücünün bildirdiği yakalama anı (paket başı) ile geri çağrı arası; paket süresini içerir.
    let yakalama = g.a_ham_s;
    let drift = g.doluluk as f64 / g.cikis_hz;
    let cikis = g.play_s - g.cb_s;
    let ms = 1000.0;
    Some(Parcalar {
        toplam: toplam * ms,
        yakalama: yakalama * ms,
        kuyruk: (toplam - yakalama - g.sabit_s - drift - cikis) * ms,
        dfn: g.sabit_s * ms,
        drift: drift * ms,
        cikis: cikis * ms,
    })
}

/// Geri çağrılarla işleme iş parçacığı arasında paylaşılan ölçüm durumu.
#[derive(Default)]
pub struct Olcum {
    taban: Mutex<Option<StreamInstant>>,
    // Yakalama kaydı (tek yazar: yakalama geri çağrısı), seqlock ile.
    seq: AtomicU64,
    idx_ilk: AtomicU64,
    cap_ns: AtomicU64,
    a_ns: AtomicU64,
    idx_sonraki: AtomicU64,
    /// DriftBuffer'a itilen toplam örnek (işleme iş parçacığı, drift kilidi tutulurken yazar).
    pub itilen: AtomicU64,
    /// Değişmez gecikme, mikrosaniye (işleme iş parçacığı yazar).
    pub sabit_us: AtomicU64,
    // Saniyelik toplamlar (µs); çıkış geri çağrısı ekler, işleme iş parçacığı boşaltır.
    n: AtomicU64,
    t_toplam: AtomicI64,
    t_yakalama: AtomicI64,
    t_drift: AtomicI64,
    t_cikis: AtomicI64,
}

/// Ortak taban anı: ilk yakalama anı. `aday` verilirse (yakalama tarafı) yoksa kurar.
fn taban_al(
    yerel: &mut Option<StreamInstant>,
    ortak: &Mutex<Option<StreamInstant>>,
    aday: Option<StreamInstant>,
) -> Option<StreamInstant> {
    if yerel.is_none() {
        let mut o = ortak.lock().unwrap_or_else(|e| e.into_inner());
        if o.is_none() {
            *o = aday;
        }
        *yerel = *o;
    }
    *yerel
}

fn sn(ns: u64) -> f64 {
    ns as f64 * 1e-9
}

impl Olcum {
    /// Yakalama geri çağrısından: `kare` bu paketteki çerçeve sayısı.
    pub fn giris(&self, yerel: &mut Option<StreamInstant>, ts: InputStreamTimestamp, kare: u64) {
        let Some(taban) = taban_al(yerel, &self.taban, Some(ts.capture)) else { return };
        let cap = ts.capture.duration_since(&taban).unwrap_or_default().as_nanos() as u64;
        let a = ts.callback.duration_since(&ts.capture).unwrap_or_default().as_nanos() as u64;
        let ilk = self.idx_sonraki.load(Relaxed);
        let s = self.seq.load(Relaxed);
        self.seq.store(s + 1, Relaxed);
        fence(Release);
        self.idx_ilk.store(ilk, Relaxed);
        self.cap_ns.store(cap, Relaxed);
        self.a_ns.store(a, Relaxed);
        self.seq.store(s + 2, Release);
        self.idx_sonraki.store(ilk + kare, Relaxed);
    }

    /// Çıkış geri çağrısından, çekmeden önce okunan `doluluk` ve `itilen` ile.
    pub fn cikis(
        &self,
        yerel: &mut Option<StreamInstant>,
        ts: OutputStreamTimestamp,
        doluluk: usize,
        itilen: u64,
        giris_hz: usize,
        cikis_hz: usize,
    ) {
        let Some(taban) = taban_al(yerel, &self.taban, None) else { return };
        let (Some(cb), Some(play)) = (ts.callback.duration_since(&taban), ts.playback.duration_since(&taban))
        else {
            return;
        };
        let s1 = self.seq.load(Acquire);
        if s1 % 2 == 1 {
            return;
        }
        let (idx_ilk, cap_ns, a_ns) = (
            self.idx_ilk.load(Relaxed),
            self.cap_ns.load(Relaxed),
            self.a_ns.load(Relaxed),
        );
        fence(Acquire);
        if self.seq.load(Relaxed) != s1 || s1 == 0 {
            return;
        }
        let g = Girdi {
            itilen,
            doluluk,
            cikis_hz: cikis_hz as f64,
            giris_hz: giris_hz as f64,
            sabit_s: self.sabit_us.load(Relaxed) as f64 * 1e-6,
            idx_ilk,
            cap_ilk_s: sn(cap_ns),
            a_ham_s: sn(a_ns),
            cb_s: cb.as_secs_f64(),
            play_s: play.as_secs_f64(),
        };
        let Some(p) = hesapla(&g) else { return };
        let us = |ms: f64| (ms * 1000.0) as i64;
        self.t_toplam.fetch_add(us(p.toplam), Relaxed);
        self.t_yakalama.fetch_add(us(p.yakalama), Relaxed);
        self.t_drift.fetch_add(us(p.drift), Relaxed);
        self.t_cikis.fetch_add(us(p.cikis), Relaxed);
        self.n.fetch_add(1, Relaxed);
    }

    /// Son saniyenin ortalama parçaları; ölçüm yoksa `None`. Toplamları sıfırlar.
    pub fn ozet_al(&self) -> Option<Parcalar> {
        let n = self.n.swap(0, Relaxed);
        let ort = |a: &AtomicI64| a.swap(0, Relaxed) as f64 / n.max(1) as f64 / 1000.0;
        let (toplam, yakalama, drift, cikis) =
            (ort(&self.t_toplam), ort(&self.t_yakalama), ort(&self.t_drift), ort(&self.t_cikis));
        if n == 0 {
            return None;
        }
        let dfn = self.sabit_us.load(Relaxed) as f64 / 1000.0;
        Some(Parcalar { toplam, yakalama, kuyruk: toplam - yakalama - dfn - drift - cikis, dfn, drift, cikis })
    }
}

impl std::fmt::Display for Parcalar {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "gecikme: toplam {:.1} ms (yakalama {:.1}, kuyruk {:.1}, DFN {:.1}, drift {:.1}, çıkış {:.1})",
            self.toplam, self.yakalama, self.kuyruk, self.dfn, self.drift, self.cikis
        )
    }
}
