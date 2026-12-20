//! Ses motoru: mikrofon yakalama -> 48 kHz mono -> 480'lik hop -> DeepFilterNet ->
//! DriftBuffer -> "CABLE Input".
//!
//! İş parçacıkları:
//! - denetim: cpal akışlarını açar/kapatır (akışlar bu iş parçacığından çıkmaz), komutları
//!   dinler, hata/kopma izler, yeniden bağlanır, `Durum` yayar.
//! - işleme: Denoiser'ı bir kez yükler; yakalanan veriyi dönüştürür, hop hop işler,
//!   DriftBuffer'a iter. Hiçbir işleme cpal geri çağrısında yapılmaz.
//! - cpal geri çağrıları: yakalama yalnız önceden ayrılmış bir kuyruğa kopyalar; çıkış yalnız
//!   DriftBuffer'dan çeker. İkisi de bellek ayırmaz, G/Ç yapmaz, kilidi kısa tutar.

use crate::auto_guc::AutoGuc;
use crate::cihaz::{cable_sec, mikrofon_adi_sec, secili_geri_geldi_mi};
use crate::denoiser::{Denoiser, HOP};
use crate::drift::DriftBuffer;
use crate::gecikme::Olcum;
pub use crate::guc::Guc;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample, SampleFormat, SizedSample};
use rubato::{FftFixedInOut, Resampler};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

const HZ: usize = 48_000;
const YENIDEN_DENEME: Duration = Duration::from_secs(2);
const VARSAYILAN_KONTROL: Duration = Duration::from_secs(2);
/// Bu süre boyunca geri çağrı gelmezse akış ölü sayılır. WASAPI çıkarılan cihazda
/// hata bildirmeden sonsuza dek bekleyebilir (cpal 0.15: `WaitForMultipleObjectsEx(INFINITE)`).
const VERI_ZAMAN_ASIMI: Duration = Duration::from_secs(1);

#[derive(Debug, Clone, PartialEq)]
pub enum Komut {
    Ac,
    Kapat,
    Mikrofon(String),
    Guc(Guc),
    Cik,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Durum {
    Calisiyor,
    Kapali,
    MikrofonYok,
    CableYok,
}

/// Araya serpilmiş çok kanallı sesi tek kanala indirir (kanal ortalaması) ve örnek hızını
/// çevirir. Hızlar eşitse yalnız indirir.
///
/// Yeniden örnekleyici `FftFixedInOut`: eşzamanlı (sabit oran), giriş ve çıkış parça boyu
/// sabit, ~10 ms'lik parçalarla gecikmesi düşük (çıkış parçasının yarısı) ve sinc'e göre
/// çok daha ucuz. Saat kaymasını zaten DriftBuffer emdiği için asenkron örnekleyici gerekmez.
pub struct Donusturucu {
    kanal: usize,
    rs: Option<FftFixedInOut<f32>>,
    birikim: Vec<f32>,
    rs_cikis: Vec<Vec<f32>>,
}

impl Donusturucu {
    /// Yeniden örnekleyicinin değişmez gecikmesi (çıkış hızında çerçeve).
    pub fn gecikme(&self) -> usize {
        self.rs.as_ref().map_or(0, |r| r.output_delay())
    }

    pub fn new(giris_hz: usize, cikis_hz: usize, kanal: usize) -> anyhow::Result<Self> {
        let rs = if giris_hz == cikis_hz {
            None
        } else {
            Some(FftFixedInOut::<f32>::new(giris_hz, cikis_hz, (giris_hz / 100).max(1), 1)?)
        };
        let rs_cikis = match &rs {
            Some(r) => vec![vec![0.0; r.output_frames_max()]],
            None => Vec::new(),
        };
        Ok(Self { kanal: kanal.max(1), rs, birikim: Vec::new(), rs_cikis })
    }

    /// `giris` (tam çerçeveler) -> tek kanal, çıkış hızında; sonuç `cikis`a eklenir.
    pub fn isle(&mut self, giris: &[f32], cikis: &mut Vec<f32>) {
        let k = self.kanal;
        self.birikim
            .extend(giris.chunks_exact(k).map(|f| f.iter().sum::<f32>() / k as f32));
        let Some(rs) = &mut self.rs else {
            cikis.append(&mut self.birikim);
            return;
        };
        let n = rs.input_frames_next();
        let mut bas = 0;
        while self.birikim.len() - bas >= n {
            let (_, m) = rs
                .process_into_buffer(&[&self.birikim[bas..bas + n]], &mut self.rs_cikis, None)
                .expect("tampon boyutları sabit");
            cikis.extend_from_slice(&self.rs_cikis[0][..m]);
            bas += n;
        }
        self.birikim.drain(..bas);
    }
}

/// Yeniden bağlanma politikası; zaman dışarıdan verilir (uyumaz).
pub struct YenidenBaglan {
    durum: Durum,
    sonraki: Option<Instant>,
}

impl YenidenBaglan {
    pub fn new() -> Self {
        Self { durum: Durum::Kapali, sonraki: None }
    }

    /// Akış hatası ya da başarısız açma: `neden` durumu, deneme 2 s sonra.
    pub fn hata(&mut self, simdi: Instant, neden: Durum) {
        self.durum = neden;
        self.sonraki = Some(simdi + YENIDEN_DENEME);
    }

    pub fn basarili(&mut self) {
        self.durum = Durum::Calisiyor;
        self.sonraki = None;
    }

    pub fn kapat(&mut self) {
        self.durum = Durum::Kapali;
        self.sonraki = None;
    }

    pub fn deneme_zamani(&self, simdi: Instant) -> bool {
        self.sonraki.is_some_and(|t| simdi >= t)
    }

    pub fn durum(&self) -> Durum {
        self.durum
    }
}

impl Default for YenidenBaglan {
    fn default() -> Self {
        Self::new()
    }
}

/// Bir bağlantının (mikrofon + CABLE) geri çağrılarla paylaşılan kısmı.
struct Hat {
    /// Yakalanan ham örnekler (araya serpilmiş, f32). Kapasite önceden ayrılır; doluysa en eski tam çerçeveler atılır.
    giris: Mutex<VecDeque<f32>>,
    giris_kapasite: usize,
    veri_var: Condvar,
    giris_hz: usize,
    giris_kanal: usize,
    /// Mono, `cikis_hz` hızında.
    drift: Mutex<DriftBuffer>,
    cikis_hz: usize,
    giris_sayac: AtomicU64,
    cikis_sayac: AtomicU64,
    /// Yalnız `TEMIZSES_IZLE` açıkken: iç gecikme ölçümü.
    olcum: Option<Olcum>,
}

fn kilitle<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn giris_akisi<T>(
    cihaz: &cpal::Device,
    cfg: &cpal::StreamConfig,
    hat: Arc<Hat>,
    hata: Arc<AtomicBool>,
) -> Result<cpal::Stream, cpal::BuildStreamError>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let mut taban = None;
    cihaz.build_input_stream(
        cfg,
        move |veri: &[T], bilgi: &cpal::InputCallbackInfo| {
            if let Some(o) = &hat.olcum {
                o.giris(&mut taban, bilgi.timestamp(), (veri.len() / hat.giris_kanal) as u64);
            }
            {
                let kap = hat.giris_kapasite;
                let k = hat.giris_kanal;
                let mut q = kilitle(&hat.giris);
                if veri.len() >= kap {
                    q.clear();
                    for &s in &veri[veri.len() - kap..] {
                        q.push_back(f32::from_sample(s));
                    }
                } else {
                    let fazlalik = (q.len() + veri.len()).saturating_sub(kap);
                    if fazlalik > 0 {
                        let sil = ((fazlalik + k - 1) / k) * k;
                        let sil = sil.min(q.len());
                        q.drain(..sil);
                    }
                    for &s in veri {
                        q.push_back(f32::from_sample(s));
                    }
                }
            }
            hat.veri_var.notify_one();
            hat.giris_sayac.fetch_add(1, Ordering::Relaxed);
        },
        move |e| {
            eprintln!("mikrofon akışı hatası: {e}");
            hata.store(true, Ordering::Relaxed);
        },
        None,
    )
}

fn cikis_akisi<T>(
    cihaz: &cpal::Device,
    cfg: &cpal::StreamConfig,
    hat: Arc<Hat>,
    hata: Arc<AtomicBool>,
) -> Result<cpal::Stream, cpal::BuildStreamError>
where
    T: SizedSample + FromSample<f32>,
{
    let kanal = cfg.channels.max(1) as usize;
    let mut mono = vec![0f32; 4096];
    let blok = mono.len() * kanal;
    let mut taban = None;
    cihaz.build_output_stream(
        cfg,
        move |veri: &mut [T], bilgi: &cpal::OutputCallbackInfo| {
            let mut ilk = true;
            for parca in veri.chunks_mut(blok) {
                let n = parca.len() / kanal;
                {
                    let mut dr = kilitle(&hat.drift);
                    // Ölçüm: yalnız ilk parçanın ilk örneği için; boşalma/hazırlanma sessizliği sayılmaz.
                    let once = hat.olcum.as_ref().filter(|_| ilk).map(|o| {
                        (dr.doluluk(), o.itilen.load(Ordering::Relaxed), dr.eksik_sayisi())
                    });
                    dr.pull(&mut mono[..n]);
                    if let (Some(o), Some((doluluk, itilen, eksik))) = (&hat.olcum, once) {
                        if dr.eksik_sayisi() == eksik {
                            o.cikis(&mut taban, bilgi.timestamp(), doluluk, itilen, hat.giris_hz, hat.cikis_hz);
                        }
                    }
                    ilk = false;
                }
                for (cerceve, &x) in parca.chunks_exact_mut(kanal).zip(&mono[..n]) {
                    cerceve.fill(T::from_sample(x.clamp(-1.0, 1.0)));
                }
            }
            hat.cikis_sayac.fetch_add(1, Ordering::Relaxed);
        },
        move |e| {
            eprintln!("CABLE akışı hatası: {e}");
            hata.store(true, Ordering::Relaxed);
        },
        None,
    )
}

struct Mikrofon {
    cihaz: cpal::Device,
    ad: String,
    /// Ayardaki mikrofon bulunamadı ya da yoktu; sistem varsayılanı izleniyor.
    varsayilan: bool,
    /// Açılış anındaki sistem varsayılanı (değişimi algılamak için).
    varsayilan_adi: Option<String>,
}

/// Seçim kuralı `mikrofon_adi_sec`te (saf, test edilir).
fn mikrofon_sec(host: &cpal::Host, ayar_mic: Option<&str>) -> Option<Mikrofon> {
    let varsayilan_adi = host.default_input_device().and_then(|d| d.name().ok());
    let mut cihazlar: Vec<(cpal::Device, String)> = host
        .input_devices()
        .ok()?
        .filter_map(|d| d.name().ok().map(|n| (d, n)))
        .collect();
    let adlar: Vec<String> = cihazlar.iter().map(|(_, n)| n.clone()).collect();
    let (i, varsayilan) = mikrofon_adi_sec(&adlar, varsayilan_adi.as_deref(), ayar_mic)?;
    let (cihaz, ad) = cihazlar.swap_remove(i);
    Some(Mikrofon { cihaz, ad, varsayilan, varsayilan_adi })
}

fn hat_yap(giris: &cpal::SupportedStreamConfig, cikis_hz: usize, izle: bool) -> Arc<Hat> {
    let giris_hz = giris.sample_rate().0 as usize;
    let giris_kanal = giris.channels().max(1) as usize;
    let giris_kapasite = giris_hz * giris_kanal;
    Arc::new(Hat {
        // 1 s'lik yer: işleme iş parçacığı takılırsa en eski tam çerçeveler atılır, bellek büyümez.
        giris: Mutex::new(VecDeque::with_capacity(giris_kapasite)),
        giris_kapasite,
        veri_var: Condvar::new(),
        giris_hz,
        giris_kanal,
        drift: Mutex::new(DriftBuffer::new(cikis_hz / 50, cikis_hz / 100)),
        cikis_hz,
        giris_sayac: AtomicU64::new(0),
        cikis_sayac: AtomicU64::new(0),
        olcum: izle.then(Olcum::default),
    })
}

fn mikrofon_ac(
    mic: &Mikrofon,
    cfg: &cpal::SupportedStreamConfig,
    hat: &Arc<Hat>,
    hata: &Arc<AtomicBool>,
) -> Result<cpal::Stream, String> {
    let sc = cfg.config();
    let (h, e) = (hat.clone(), hata.clone());
    let akis = match cfg.sample_format() {
        SampleFormat::F32 => giris_akisi::<f32>(&mic.cihaz, &sc, h, e),
        SampleFormat::I16 => giris_akisi::<i16>(&mic.cihaz, &sc, h, e),
        SampleFormat::U16 => giris_akisi::<u16>(&mic.cihaz, &sc, h, e),
        f => return Err(format!("desteklenmeyen mikrofon biçimi {f:?}")),
    }
    .map_err(|e| e.to_string())?;
    akis.play().map_err(|e| e.to_string())?;
    Ok(akis)
}

fn cable_ac(
    cihaz: &cpal::Device,
    cfg: &cpal::SupportedStreamConfig,
    hat: &Arc<Hat>,
    hata: &Arc<AtomicBool>,
) -> Result<cpal::Stream, String> {
    let sc = cfg.config();
    let (h, e) = (hat.clone(), hata.clone());
    let akis = match cfg.sample_format() {
        SampleFormat::F32 => cikis_akisi::<f32>(cihaz, &sc, h, e),
        SampleFormat::I16 => cikis_akisi::<i16>(cihaz, &sc, h, e),
        SampleFormat::U16 => cikis_akisi::<u16>(cihaz, &sc, h, e),
        f => return Err(format!("desteklenmeyen CABLE biçimi {f:?}")),
    }
    .map_err(|e| e.to_string())?;
    akis.play().map_err(|e| e.to_string())?;
    Ok(akis)
}

struct Akislar {
    _giris: cpal::Stream,
    _cikis: cpal::Stream,
    hat: Arc<Hat>,
    giris_hata: Arc<AtomicBool>,
    cikis_hata: Arc<AtomicBool>,
    mic: Mikrofon,
    /// Veri akış denetimi: son görülen sayaçlar ve zamanı.
    son_sayac: (u64, u64),
    son_ilerleme: Instant,
    varsayilan_kontrol: Instant,
}

fn ac(host: &cpal::Host, ayar_mic: Option<&str>, izle: bool) -> Result<Akislar, Durum> {
    let cikislar: Vec<cpal::Device> = host.output_devices().map(|d| d.collect()).unwrap_or_default();
    let adlar: Vec<String> = cikislar.iter().map(|d| d.name().unwrap_or_default()).collect();
    let cable = &cikislar[cable_sec(&adlar)?];
    let ccfg = cable.default_output_config().map_err(|_| Durum::CableYok)?;

    let mic = mikrofon_sec(host, ayar_mic).ok_or(Durum::MikrofonYok)?;
    let gcfg = mic.cihaz.default_input_config().map_err(|_| Durum::MikrofonYok)?;

    let hat = hat_yap(&gcfg, ccfg.sample_rate().0 as usize, izle);
    let giris_hata = Arc::new(AtomicBool::new(false));
    let cikis_hata = Arc::new(AtomicBool::new(false));

    let giris = mikrofon_ac(&mic, &gcfg, &hat, &giris_hata).map_err(|e| {
        eprintln!("mikrofon açılamadı ({}): {e}", mic.ad);
        Durum::MikrofonYok
    })?;

    let cikis = cable_ac(cable, &ccfg, &hat, &cikis_hata).map_err(|e| {
        eprintln!("CABLE Input açılamadı: {e}");
        Durum::CableYok
    })?;

    Ok(Akislar {
        _giris: giris,
        _cikis: cikis,
        hat,
        giris_hata,
        cikis_hata,
        mic,
        son_sayac: (0, 0),
        son_ilerleme: Instant::now(),
        varsayilan_kontrol: Instant::now(),
    })
}

enum IsMesaj {
    Hat(Option<Arc<Hat>>),
    Guc(Guc),
    Cik,
}

#[cfg(windows)]
fn oncelik_yukselt() {
    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_HIGHEST};
    // Çıkış geri çağrısı DriftBuffer kilidini bu iş parçacığıyla paylaşır; kilit tutulurken
    // önceliği düşük kalıp kesilmesin diye yükseltilir.
    unsafe {
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
    }
}

#[cfg(not(windows))]
fn oncelik_yukselt() {}

fn rms_db(x: &[f32]) -> f32 {
    let rms = (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt();
    (20.0 * rms.log10()).max(-120.0)
}

/// İşleme iş parçacığı. `izle`: saniyede bir giriş seviyesi, atten, tampon ve hop süresi yazar.
fn isleme_dongusu(rx: Receiver<IsMesaj>, mut guc: Guc, izle: bool) {
    oncelik_yukselt();
    let mut d = match Denoiser::new(guc.atten_db().unwrap_or(30.0)) {
        Ok(d) => Some(d),
        Err(e) => {
            eprintln!("DeepFilterNet yüklenemedi, ses işlenmeden geçirilecek: {e:#}");
            None
        }
    };
    let mut auto = AutoGuc::new();
    let mut hat: Option<Arc<Hat>> = None;
    let mut cevirici: Option<(Donusturucu, Donusturucu)> = None;
    let (mut ham, mut mono, mut cikan) = (Vec::new(), Vec::new(), Vec::new());
    let mut model_hatasi: u64 = 0;
    let mut atten = guc.atten_db().unwrap_or(30.0);
    // izleme istatistikleri
    let (mut iz_hop, mut iz_kare, mut iz_en_uzun, mut iz_eksik) = (0u32, 0f64, Duration::ZERO, 0u64);

    loop {
        loop {
            let m = if hat.is_some() {
                match rx.try_recv() {
                    Ok(m) => m,
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return,
                }
            } else {
                match rx.recv() {
                    Ok(m) => m,
                    Err(_) => return,
                }
            };
            match m {
                IsMesaj::Hat(h) => {
                    cevirici = None;
                    mono.clear();
                    if let Some(h) = &h {
                        match (
                            Donusturucu::new(h.giris_hz, HZ, h.giris_kanal),
                            Donusturucu::new(HZ, h.cikis_hz, 1),
                        ) {
                            (Ok(g), Ok(c)) => cevirici = Some((g, c)),
                            (Err(e), _) | (_, Err(e)) => eprintln!("dönüştürücü kurulamadı: {e:#}"),
                        }
                    }
                    hat = if cevirici.is_some() { h } else { None };
                    if let (Some(h), Some((g, c))) = (&hat, &cevirici) {
                        if let Some(o) = &h.olcum {
                            let dfn = d.as_ref().map_or(0, |d| d.gecikme_ornek());
                            let s = (dfn + g.gecikme()) as f64 / HZ as f64 + c.gecikme() as f64 / h.cikis_hz as f64;
                            o.sabit_us.store((s * 1e6) as u64, Ordering::Relaxed);
                        }
                    }
                }
                IsMesaj::Guc(g) => {
                    guc = g;
                    if let Some(a) = g.atten_db() {
                        atten = a;
                        if let Some(d) = d.as_mut() {
                            d.set_atten(a);
                        }
                    }
                }
                IsMesaj::Cik => {
                    if model_hatasi > 0 {
                        eprintln!("DeepFilterNet hatası toplam {model_hatasi} hop");
                    }
                    return;
                }
            }
        }
        let (Some(h), Some((gc, cc))) = (&hat, &mut cevirici) else { continue };

        {
            let mut q = kilitle(&h.giris);
            if q.is_empty() {
                q = h.veri_var.wait_timeout(q, Duration::from_millis(50)).unwrap_or_else(|e| e.into_inner()).0;
            }
            ham.extend(q.drain(..));
        }
        gc.isle(&ham, &mut mono);
        ham.clear();

        let mut bas = 0;
        while mono.len() - bas >= HOP {
            let giris: &[f32; HOP] = mono[bas..bas + HOP].try_into().expect("HOP");
            let mut cikis = [0f32; HOP];
            let basla = Instant::now();
            match d.as_mut() {
                Some(d) => {
                    let lsnr = d.process_hop(giris, &mut cikis);
                    // process_hop hatada girişi aynen geçirip -15 döner; sıfır olmayan girişin
                    // bit bit aynı çıkması model çıktısında pratikte olmaz.
                    if lsnr == -15.0 && cikis == *giris && giris.iter().any(|&x| x != 0.0) {
                        model_hatasi += 1;
                        if model_hatasi % 6000 == 0 {
                            eprintln!("DeepFilterNet hatası sürüyor: {model_hatasi} hop");
                        }
                    }
                    if guc == Guc::Otomatik {
                        atten = auto.update(lsnr, rms_db(giris));
                        d.set_atten(atten);
                    }
                }
                None => cikis.copy_from_slice(giris),
            }
            cikan.clear();
            cc.isle(&cikis, &mut cikan);
            {
                let mut dr = kilitle(&h.drift);
                dr.push(&cikan);
                if let Some(o) = &h.olcum {
                    o.itilen.fetch_add(cikan.len() as u64, Ordering::Relaxed);
                }
            }
            bas += HOP;

            if izle {
                iz_hop += 1;
                iz_kare += giris.iter().map(|&x| (x * x) as f64).sum::<f64>();
                iz_en_uzun = iz_en_uzun.max(basla.elapsed());
                if iz_hop == 100 {
                    let (doluluk, eksik) = {
                        let dr = kilitle(&h.drift);
                        (dr.doluluk(), dr.eksik_sayisi())
                    };
                    let seviye = 10.0 * (iz_kare / (100 * HOP) as f64).max(1e-12).log10();
                    eprintln!(
                        "izle: giriş {seviye:.1} dBFS, atten {atten:.0} dB, tampon {doluluk}, eksik +{}, en uzun hop {:.2} ms",
                        eksik - iz_eksik,
                        iz_en_uzun.as_secs_f64() * 1000.0
                    );
                    (iz_hop, iz_kare, iz_en_uzun, iz_eksik) = (0, 0.0, Duration::ZERO, eksik);
                    if let Some(p) = h.olcum.as_ref().and_then(|o| o.ozet_al()) {
                        eprintln!("{p}");
                    }
                }
            }
        }
        mono.drain(..bas);
    }
}

/// Motoru başlatır (`acik`: başlangıçta akışlar açılsın mı). Komutlar `Sender`a, durum değişimleri `Receiver`dan.
/// `TEMIZSES_IZLE` ortam değişkeni varsa işleme iş parçacığı saniyede bir istatistik yazar.
pub fn baslat(ayar_mic: Option<String>, guc: Guc, acik: bool) -> (Sender<Komut>, Receiver<Durum>) {
    let (komut_tx, komut_rx) = mpsc::channel();
    let (durum_tx, durum_rx) = mpsc::channel();
    let izle = std::env::var_os("TEMIZSES_IZLE").is_some();
    thread::Builder::new()
        .name("temizses-denetim".into())
        .spawn(move || denetim(komut_rx, durum_tx, ayar_mic, guc, acik, izle))
        .expect("denetim iş parçacığı");
    (komut_tx, durum_rx)
}

struct Denetim {
    host: cpal::Host,
    ayar_mic: Option<String>,
    akis: Option<Akislar>,
    yb: YenidenBaglan,
    is_tx: Sender<IsMesaj>,
    izle: bool,
}

impl Denetim {
    fn durdur(&mut self) {
        self.akis = None; // akışlar düşer: CABLE'a artık bir şey yazılmaz
        let _ = self.is_tx.send(IsMesaj::Hat(None));
    }

    fn dene(&mut self) {
        self.durdur(); // eskiyi önce kapat
        match ac(&self.host, self.ayar_mic.as_deref(), self.izle) {
            Ok(a) => {
                eprintln!("ses: \"{}\" -> CABLE Input", a.mic.ad);
                let _ = self.is_tx.send(IsMesaj::Hat(Some(a.hat.clone())));
                self.akis = Some(a);
                self.yb.basarili();
            }
            Err(d) => self.yb.hata(Instant::now(), d),
        }
    }

    /// Açık akışta hata/kopma ya da varsayılan mikrofon değişimi var mı?
    fn denetle(&mut self, simdi: Instant) {
        let Some(a) = &mut self.akis else {
            if self.yb.deneme_zamani(simdi) {
                self.dene();
            }
            return;
        };
        let sayac = (a.hat.giris_sayac.load(Ordering::Relaxed), a.hat.cikis_sayac.load(Ordering::Relaxed));
        let mut neden = None;
        if a.giris_hata.load(Ordering::Relaxed) {
            neden = Some(Durum::MikrofonYok);
        } else if a.cikis_hata.load(Ordering::Relaxed) {
            neden = Some(Durum::CableYok);
        } else if sayac.0 != a.son_sayac.0 && sayac.1 != a.son_sayac.1 {
            a.son_sayac = sayac;
            a.son_ilerleme = simdi;
        } else if simdi - a.son_ilerleme >= VERI_ZAMAN_ASIMI {
            let durgun = if sayac.0 == a.son_sayac.0 { Durum::MikrofonYok } else { Durum::CableYok };
            eprintln!("akış durdu ({durgun:?})");
            neden = Some(durgun);
        }
        if let Some(n) = neden {
            self.durdur();
            self.yb.hata(simdi, n);
            return;
        }
        if a.mic.varsayilan && simdi - a.varsayilan_kontrol >= VARSAYILAN_KONTROL {
            a.varsayilan_kontrol = simdi;
            if let Some(hedef) = self.ayar_mic.as_deref() {
                let adlar: Vec<String> = self
                    .host
                    .input_devices()
                    .map(|ds| ds.filter_map(|d| d.name().ok()).collect())
                    .unwrap_or_default();
                if secili_geri_geldi_mi(&adlar, Some(hedef), true) {
                    eprintln!("seçili mikrofon geri geldi: \"{hedef}\"");
                    self.dene();
                    return;
                }
            }
            let eski = a.mic.varsayilan_adi.clone();
            let simdiki = self.host.default_input_device().and_then(|d| d.name().ok());
            if simdiki != eski {
                eprintln!("varsayılan mikrofon değişti: {simdiki:?}");
                self.dene();
            }
        }
    }
}

fn denetim(rx: Receiver<Komut>, durum_tx: Sender<Durum>, ayar_mic: Option<String>, guc: Guc, mut acik: bool, izle: bool) {
    let (is_tx, is_rx) = mpsc::channel();
    let isleyici = thread::Builder::new()
        .name("temizses-isleme".into())
        .spawn(move || isleme_dongusu(is_rx, guc, izle))
        .expect("işleme iş parçacığı");
    let mut dt = Denetim { host: cpal::default_host(), ayar_mic, akis: None, yb: YenidenBaglan::new(), is_tx, izle };
    let mut son: Option<Durum> = None;
    if acik {
        dt.dene();
    } else {
        dt.yb.kapat();
    }
    loop {
        let d = dt.yb.durum();
        if son != Some(d) {
            son = Some(d);
            eprintln!("durum: {d:?}");
            let _ = durum_tx.send(d);
        }
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(Komut::Ac) => {
                if !acik {
                    acik = true;
                    dt.dene();
                }
            }
            Ok(Komut::Kapat) => {
                acik = false;
                dt.durdur();
                dt.yb.kapat();
            }
            Ok(Komut::Mikrofon(ad)) => {
                dt.ayar_mic = Some(ad);
                if acik {
                    dt.dene();
                }
            }
            Ok(Komut::Guc(g)) => {
                let _ = dt.is_tx.send(IsMesaj::Guc(g));
            }
            Ok(Komut::Cik) | Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {}
        }
        if acik {
            dt.denetle(Instant::now());
        }
    }
    dt.durdur();
    let _ = dt.is_tx.send(IsMesaj::Cik);
    let _ = isleyici.join();
}

/// Canlı deneme (CABLE gerekmez): mikrofonu açar, gerçek işleme döngüsünü `sure` boyunca
/// izleme günlüğüyle çalıştırır; çıkış hiçbir cihaza yazılmaz.
pub fn mikrofon_dene(ayar_mic: Option<&str>, guc: Guc, sure: Duration) -> anyhow::Result<()> {
    let host = cpal::default_host();
    let mic = mikrofon_sec(&host, ayar_mic).ok_or_else(|| anyhow::anyhow!("mikrofon yok"))?;
    let cfg = mic.cihaz.default_input_config()?;
    eprintln!(
        "mikrofon: \"{}\" {} Hz, {} kanal, {:?}",
        mic.ad,
        cfg.sample_rate().0,
        cfg.channels(),
        cfg.sample_format()
    );
    let hat = hat_yap(&cfg, HZ, true);
    let hata = Arc::new(AtomicBool::new(false));
    let akis = mikrofon_ac(&mic, &cfg, &hat, &hata).map_err(|e| anyhow::anyhow!(e))?;
    let (tx, rx) = mpsc::channel();
    let isleyici = thread::spawn(move || isleme_dongusu(rx, guc, true));
    let _ = tx.send(IsMesaj::Hat(Some(hat.clone())));
    thread::sleep(sure);
    let _ = tx.send(IsMesaj::Cik);
    let _ = isleyici.join();
    drop(akis);
    eprintln!(
        "bitti: {} yakalama geri çağrısı, akış hatası: {}",
        hat.giris_sayac.load(Ordering::Relaxed),
        hata.load(Ordering::Relaxed)
    );
    Ok(())
}
