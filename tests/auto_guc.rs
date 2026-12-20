use temizses::auto_guc::AutoGuc;

fn calistir(a: &mut AutoGuc, n: usize, lsnr: f32, rms: f32) -> f32 {
    let mut son = 0.0;
    for _ in 0..n {
        son = a.update(lsnr, rms);
    }
    son
}

#[test]
fn sessiz_oda_orta() {
    let mut a = AutoGuc::new();
    let v = calistir(&mut a, 1000, 0.0, -63.0);
    assert!((30.0..=32.0).contains(&v), "v = {v}");
}

#[test]
fn gurultu_artinca_hizli() {
    let mut a = AutoGuc::new();
    calistir(&mut a, 500, 0.0, -63.0);
    // 0.5 s medyan ~0.25 s gecikme ekler (controller ruling R7): 100 yerine 125 hop.
    let v = calistir(&mut a, 125, 0.0, -48.0);
    assert!(v > 85.0, "v = {v}");
}

#[test]
fn gurultu_azalinca_yavas() {
    let mut a = AutoGuc::new();
    calistir(&mut a, 500, 0.0, -63.0);
    calistir(&mut a, 300, 0.0, -48.0);
    let v = calistir(&mut a, 100, 0.0, -63.0);
    assert!(v > 60.0, "100 hop sonra v = {v}");
    let v = calistir(&mut a, 1500, 0.0, -63.0);
    assert!(v < 35.0, "1500 hop sonra v = {v}");
}

#[test]
fn konusma_tabani_oynatmaz() {
    let mut a = AutoGuc::new();
    calistir(&mut a, 500, 0.0, -63.0);
    let v = calistir(&mut a, 300, 20.0, -30.0);
    assert!((30.0..=32.0).contains(&v), "v = {v}");
}

#[test]
fn tik_sesleri_tabani_oynatmaz() {
    let mut a = AutoGuc::new();
    calistir(&mut a, 500, 0.0, -63.0);
    let mut en_cok = 0.0f32;
    for i in 0..1000 {
        let rms = if i % 20 == 0 { -45.0 } else { -63.0 };
        en_cok = en_cok.max(a.update(0.0, rms));
    }
    assert!(en_cok <= 35.0, "en_cok = {en_cok}");
}

#[test]
fn sonlu_olmayan_girdi_zehirlemez() {
    let mut a = AutoGuc::new();
    calistir(&mut a, 100, 0.0, -63.0);
    for _ in 0..200 {
        for (l, r) in [(0.0, f32::NEG_INFINITY), (0.0, f32::NAN), (f32::NAN, -63.0), (f32::NAN, f32::NAN)] {
            let v = a.update(l, r);
            assert!(v.is_finite() && (30.0..=100.0).contains(&v), "v = {v}");
        }
    }
    // normal davranış sürer: gürültü artınca yükselir
    let v = calistir(&mut a, 500, 0.0, -48.0);
    assert!(v > 85.0, "v = {v}");
}

#[test]
fn sonsuz_rms_nan_yapmaz() {
    let mut a = AutoGuc::new();
    calistir(&mut a, 50, 0.0, -63.0);
    let v = a.update(0.0, f32::INFINITY);
    assert!(v.is_finite() && (30.0..=100.0).contains(&v), "v = {v}");
    for _ in 0..200 {
        let v = a.update(0.0, -63.0);
        assert!(v.is_finite() && (30.0..=100.0).contains(&v), "v = {v}");
    }
}
