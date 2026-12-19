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
    // Referans: kütüphane varsayılanlarıyla aynı eşikler (CLI varsayılanları farklı), -D yok.
    let durum = Command::new(REFERANS_EXE)
        .args(["-a", "100", "--min-db-thresh", "-10", "--max-db-erb-thresh", "30"])
        .args(["--max-db-df-thresh", "20", "--reduce-mask", "2", "-o"])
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
    // Referans yalnız tam hop'ları işler; kuyruk (kısmi hop) sıfır kalır.
    let tam = girdi.len() / HOP * HOP;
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
