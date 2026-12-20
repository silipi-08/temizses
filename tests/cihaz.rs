use std::time::{Duration, Instant};
use temizses::cihaz::{cable_sec, dongu_cihazi_mi, mikrofon_adi_sec, secili_geri_geldi_mi};
use temizses::ses::{Donusturucu, Durum, YenidenBaglan};

#[test]
fn dongu_cihazlari_listelenmez() {
    assert!(dongu_cihazi_mi("Mikrofon (NVIDIA Broadcast)"));
    assert!(dongu_cihazi_mi("Microphone (NVIDIA Broadcast)"));
    assert!(dongu_cihazi_mi("CABLE Output (VB-Audio Virtual Cable)"));
    assert!(!dongu_cihazi_mi("Mikrofon Dizisi (Realtek(R) Audio)"));
}

/// Hann pencereli DFT genliği, `f` Hz'de.
fn genlik(x: &[f32], f: f64, hz: f64) -> f64 {
    let n = x.len() as f64;
    let (mut re, mut im) = (0.0f64, 0.0f64);
    for (i, &s) in x.iter().enumerate() {
        let w = 0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / n).cos();
        let a = 2.0 * std::f64::consts::PI * f * i as f64 / hz;
        re += w * s as f64 * a.cos();
        im -= w * s as f64 * a.sin();
    }
    (re * re + im * im).sqrt()
}

fn baskin_frekans(x: &[f32], hz: f64) -> f64 {
    let en_iyi = |adaylar: &mut dyn Iterator<Item = f64>| {
        adaylar
            .map(|f| (f, genlik(x, f, hz)))
            .fold((0.0, -1.0), |a, b| if b.1 > a.1 { b } else { a })
            .0
    };
    let kaba = en_iyi(&mut (1..240).map(|k| k as f64 * 100.0));
    en_iyi(&mut (-100..=100).map(|d| kaba + d as f64))
}

#[test]
fn donusum_44k_stereo() {
    // 1 s, 44.1 kHz stereo, 1 kHz; sol 0.6, sağ 0.2 genlik -> ortalama 0.4.
    let mut giris = Vec::with_capacity(2 * 44_100);
    for i in 0..44_100 {
        let s = (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / 44_100.0).sin();
        giris.push(0.6 * s);
        giris.push(0.2 * s);
    }
    let mut d = Donusturucu::new(44_100, 48_000, 2).unwrap();
    let mut cikis = Vec::new();
    for parca in giris.chunks(2 * 256) {
        d.isle(parca, &mut cikis);
    }
    assert_eq!(cikis.len(), 48_000);

    let f = baskin_frekans(&cikis, 48_000.0);
    assert!((f - 1000.0).abs() <= 5.0, "baskın frekans {f} Hz");

    // Kanal ortalaması (toplam değil): oturmuş bölümde genlik ~0.4.
    let oturmus = &cikis[4_800..];
    let rms = (oturmus.iter().map(|x| x * x).sum::<f32>() / oturmus.len() as f32).sqrt();
    let beklenen = 0.4 / 2f32.sqrt();
    assert!((rms - beklenen).abs() < 0.05 * beklenen, "rms {rms}, beklenen {beklenen}");
}

#[test]
fn cable_yoksa_hata_turu() {
    let adlar: Vec<String> = vec!["Hoparlör (Realtek(R) Audio)".into(), "Speakers (NVIDIA Broadcast)".into()];
    assert_eq!(cable_sec(&adlar), Err(Durum::CableYok));

    // 16 kanallı VB-Cable girişi seçilmez.
    let adlar: Vec<String> = vec!["CABLE In 16 Ch (VB-Audio Virtual Cable)".into()];
    assert_eq!(cable_sec(&adlar), Err(Durum::CableYok));

    let adlar: Vec<String> = vec!["Hoparlör (Realtek(R) Audio)".into(), "CABLE Input (VB-Audio Virtual Cable)".into()];
    assert_eq!(cable_sec(&adlar), Ok(1));

    let adlar: Vec<String> = vec![
        "CABLE In 16 Ch (VB-Audio Virtual Cable)".into(),
        "Kulaklıklar (Realtek(R) Audio)".into(),
        "CABLE Input (VB-Audio Virtual Cable)".into(),
    ];
    assert_eq!(cable_sec(&adlar), Ok(2));
}

fn adlar(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| s.to_string()).collect()
}

#[test]
fn mikrofon_secimi() {
    let girisler = adlar(&[
        "System Virtual Line (ASUS Utility)",
        "Mikrofon (NVIDIA Broadcast)",
        "CABLE Output (VB-Audio Virtual Cable)",
        "Mikrofon (Realtek(R) Audio)",
        "Mikrofon Dizisi (Realtek(R) Audio)",
    ]);
    // Ayardaki mikrofon varsa o (varsayılan izlenmez).
    assert_eq!(
        mikrofon_adi_sec(&girisler, Some("Mikrofon (NVIDIA Broadcast)"), Some("Mikrofon (Realtek(R) Audio)")),
        Some((3, false))
    );
    // Varsayılan döngü cihazıysa: döngü olmayanlardan mikrofon dizisi tercih edilir.
    assert_eq!(mikrofon_adi_sec(&girisler, Some("Mikrofon (NVIDIA Broadcast)"), None), Some((4, true)));
    // Ayar bir döngü cihazıysa ya da yoksa: varsayılan (döngü değilse) kullanılır.
    assert_eq!(
        mikrofon_adi_sec(&girisler, Some("Mikrofon (Realtek(R) Audio)"), Some("CABLE Output (VB-Audio Virtual Cable)")),
        Some((3, true))
    );
    assert_eq!(
        mikrofon_adi_sec(&girisler, Some("Mikrofon (Realtek(R) Audio)"), Some("Çıkarılmış USB mikrofon")),
        Some((3, true))
    );
    // Yalnız döngü cihazları: mikrofon yok.
    let dongu = adlar(&["Mikrofon (NVIDIA Broadcast)", "CABLE Output (VB-Audio Virtual Cable)"]);
    assert_eq!(mikrofon_adi_sec(&dongu, Some("Mikrofon (NVIDIA Broadcast)"), None), None);
}

#[test]
fn yeniden_baglan_hata_sonrasi() {
    let t0 = Instant::now();
    let ms = |n: u64| t0 + Duration::from_millis(n);
    let mut y = YenidenBaglan::new();
    y.basarili();
    assert_eq!(y.durum(), Durum::Calisiyor);

    // Akış hatası: MikrofonYok, deneme 2 s sonra.
    y.hata(t0, Durum::MikrofonYok);
    assert_eq!(y.durum(), Durum::MikrofonYok);
    assert!(!y.deneme_zamani(ms(1_999)));
    assert!(y.deneme_zamani(ms(2_000)));

    // Deneme başarısız: yine MikrofonYok, sonraki deneme 2 s sonra.
    y.hata(ms(2_000), Durum::MikrofonYok);
    assert_eq!(y.durum(), Durum::MikrofonYok);
    assert!(!y.deneme_zamani(ms(3_999)));
    assert!(y.deneme_zamani(ms(4_000)));

    // Deneme başarılı.
    y.basarili();
    assert_eq!(y.durum(), Durum::Calisiyor);
    assert!(!y.deneme_zamani(ms(100_000)));

    // Kapatılınca deneme yapılmaz.
    y.hata(ms(5_000), Durum::CableYok);
    y.kapat();
    assert_eq!(y.durum(), Durum::Kapali);
    assert!(!y.deneme_zamani(ms(100_000)));
}

#[test]
fn secili_mikrofon_geri_donusu() {
    let girisler = adlar(&["Mikrofon Dizisi (Realtek(R) Audio)", "USB Mikrofon"]);
    // Varsayılan izleniyorken ayardaki mikrofon geri geldiyse true.
    assert!(secili_geri_geldi_mi(&girisler, Some("USB Mikrofon"), true));
    // Zaten seçili mikrofon aktifse (varsayılan izlenmiyorsa) false.
    assert!(!secili_geri_geldi_mi(&girisler, Some("USB Mikrofon"), false));
    // Hâlâ takılı değilse false.
    assert!(!secili_geri_geldi_mi(&girisler, Some("Yok USB"), true));
    // Ayar yoksa veya döngü cihazıysa false.
    assert!(!secili_geri_geldi_mi(&girisler, None, true));
    let dongu = adlar(&["Mikrofon (NVIDIA Broadcast)"]);
    assert!(!secili_geri_geldi_mi(&dongu, Some("Mikrofon (NVIDIA Broadcast)"), true));
}
