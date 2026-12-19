use temizses::gecikme::{hesapla, Girdi};

fn girdi() -> Girdi {
    // 48 kHz her iki yanda. Paket 480 çerçeve, ilk çerçeve 1000. örnek, t=2.000 s'de yakalandı.
    // Çıkış başı: 3000. itilen örnek (itilen 3960 - doluluk 960), DFN 1440 örnek (30 ms)
    // => kaynak giriş örneği 1560 => yakalanma anı 2.000 + 560/48000 s.
    Girdi {
        itilen: 3960,
        doluluk: 960,
        cikis_hz: 48000.0,
        giris_hz: 48000.0,
        sabit_s: 0.030,
        idx_ilk: 1000,
        cap_ilk_s: 2.0,
        a_ham_s: 0.025,
        cb_s: 2.100,
        play_s: 2.110,
    }
}

#[test]
fn toplam_ve_parcalar_tutarli() {
    let p = hesapla(&girdi()).expect("geçerli");
    let cap = 2.0 + 560.0 / 48000.0;
    assert!((p.toplam - (2.110 - cap) * 1000.0).abs() < 1e-6);
    assert!((p.dfn - 30.0).abs() < 1e-9);
    assert!((p.drift - 20.0).abs() < 1e-9);
    assert!((p.cikis - 10.0).abs() < 1e-6);
    assert!((p.yakalama - 25.0).abs() < 1e-9);
    let toplam = p.yakalama + p.kuyruk + p.dfn + p.drift + p.cikis;
    assert!((toplam - p.toplam).abs() < 1e-9);
}

#[test]
fn farkli_hizlar_ve_tutarsiz_girdi() {
    let mut g = girdi();
    g.giris_hz = 16000.0; // giriş indisleri 16 kHz'de sayılır
    g.idx_ilk = 333;
    let p = hesapla(&g).expect("geçerli");
    let kaynak_idx = (3000.0 / 48000.0 - 0.030) * 16000.0; // 512
    let cap = 2.0 + (kaynak_idx - 333.0) / 16000.0;
    assert!((p.toplam - (2.110 - cap) * 1000.0).abs() < 1e-6);

    let mut g = girdi();
    g.doluluk = 5000; // doluluk itilenden büyük
    assert!(hesapla(&g).is_none());
    let mut g = girdi();
    g.play_s = 1.0; // çalma, yakalamadan önce
    assert!(hesapla(&g).is_none());
}
