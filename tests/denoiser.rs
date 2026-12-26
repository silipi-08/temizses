use df::tract::{DfParams, DfTract, ReduceMask, RuntimeParams};
use ndarray::{ArrayView2, ArrayViewMut2};
use std::path::Path;
use std::process::Command;
use temizses::Denoiser;

const GIRIS: &str = "D:/karantina/DeepFilterNet/assets/noisy_snr0.wav";
const REFERANS_EXE: &str = "D:/karantina/dfn-target/release/deep-filter.exe";
const HOP: usize = 480;

/// DFN wav okuyucusu gibi: i16 / 32767.
fn oku(yol: &Path) -> Vec<f32> {
    let mut r = hound::WavReader::open(yol).unwrap();
    assert_eq!(r.spec().sample_rate, 48_000);
    assert_eq!(r.spec().channels, 1);
    r.samples::<i16>().map(|s| s.unwrap() as f32 / 32767.0).collect()
}

#[test]
fn ayni_cikis_cli_ile() {
    let ref_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("target").join("ref");
    std::fs::create_dir_all(&ref_dir).unwrap();
    // Referans: saf CLI varsayılanları (post-filter kapalı, atten 100), -D yok.
    let durum = Command::new(REFERANS_EXE)
        .arg("-o")
        .arg(&ref_dir)
        .arg(GIRIS)
        .status()
        .expect("referans exe çalışmadı");
    assert!(durum.success());

    let girdi = oku(Path::new(GIRIS));
    let referans = oku(&ref_dir.join("noisy_snr0.wav"));
    assert_eq!(girdi.len(), referans.len(), "uzunluk farklı");

    let mut d = Denoiser::new(100.0).unwrap();
    let mut cikti = vec![0f32; girdi.len()];
    // İlk 1,2 sn: eşik CLI ile aynı. Sonrasında konuşma duraklarsa eşik bilerek yükselir, çıkış ayrılır.
    let tam = 120 * HOP;
    for (g, c) in girdi[..tam].chunks_exact(HOP).zip(cikti[..tam].chunks_exact_mut(HOP)) {
        d.process_hop(g.try_into().unwrap(), c.try_into().unwrap());
    }
    let fark = cikti[..tam]
        .iter()
        .zip(&referans[..tam])
        .map(|(a, b)| (a - b).abs())
        .fold(0f32, f32::max);
    assert!(fark < 1e-3, "max fark {fark}");
}

/// Ham kaydın 60-82 sn'si konuşma + klavye, 82-100 sn'si yalnız klavye ve fare.
/// Baştaki konuşma şart: model sıfırdan başlarsa klavye neredeyse hiç sızmıyor.
/// Eşik -15'te 63 kare sızıyordu.
#[test]
fn klavye_sizintisi_az() {
    let ham = oku(Path::new("D:/olcum/broadcast-ab/ham.wav"));
    let mut d = Denoiser::new(100.0).unwrap();
    let mut c = [0f32; HOP];
    let mut sizan = 0;
    for (i, g) in ham[60 * 48_000..100 * 48_000].chunks_exact(HOP).enumerate() {
        d.process_hop(g.try_into().unwrap(), &mut c);
        let guc = c.iter().map(|x| x * x).sum::<f32>() / HOP as f32;
        if i >= 22 * 100 && 10.0 * guc.log10() > -65.0 {
            sizan += 1;
        }
    }
    assert!(sizan <= 45, "sızan kare {sizan}");
}

/// Konuşurken klavyeye basınca kelimeler yutulmamalı: sabit -15 eşiğinde duyulan karelerin
/// en çok %5'i susabilir. Ham kaydın 35-50 sn'si konuşma (modelin geçmişi için), 50-80 sn'si
/// konuşma + klavye.
#[test]
fn konusurken_klavye_kelime_yutturmuyor() {
    let ham = oku(Path::new("D:/olcum/broadcast-ab/ham.wav"));
    let rp = RuntimeParams::default_with_ch(1)
        .with_atten_lim(100.0)
        .with_thresholds(-15.0, 35.0, 35.0)
        .with_mask_reduce(ReduceMask::MAX);
    let mut eski = DfTract::new(DfParams::default(), &rp).unwrap();
    let mut yeni = Denoiser::new(100.0).unwrap();
    let db = |x: &[f32; HOP]| 10.0 * (x.iter().map(|v| v * v).sum::<f32>() / HOP as f32 + 1e-12).log10();
    let (mut e, mut y) = ([0f32; HOP], [0f32; HOP]);
    let (mut duyulan, mut susan) = (0, 0);
    for (i, g) in ham[35 * 48_000..80 * 48_000].chunks_exact(HOP).enumerate() {
        eski.process(
            ArrayView2::from_shape((1, HOP), g).unwrap(),
            ArrayViewMut2::from_shape((1, HOP), &mut e[..]).unwrap(),
        )
        .unwrap();
        yeni.process_hop(g.try_into().unwrap(), &mut y);
        if i >= 15 * 100 && db(&e) > -50.0 {
            duyulan += 1;
            susan += (db(&e) - db(&y) > 15.0) as usize;
        }
    }
    assert!(duyulan > 1000, "duyulan kare {duyulan}");
    assert!(susan * 20 <= duyulan, "{duyulan} karenin {susan} tanesi sustu");
}
