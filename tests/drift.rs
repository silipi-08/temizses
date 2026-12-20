use temizses::drift::DriftBuffer;

const HOP: usize = 480;
const TIK_SAYISI: usize = 6000; // 10 ms x 6000 = 60 s

fn dolu(n: usize) -> Vec<f32> {
    vec![0.5; n]
}

#[test]
fn hizli_uretici_sinirli() {
    let mut d = DriftBuffer::new(960, 480);
    let mut out = vec![0.0f32; HOP];
    let mut en_cok = 0;
    for _ in 0..TIK_SAYISI {
        d.push(&dolu(HOP + 1));
        d.pull(&mut out);
        en_cok = en_cok.max(d.doluluk()); // pull sonrası doluluk
    }
    assert!(en_cok <= 1440, "doluluk {en_cok} > 1440");
}

#[test]
fn yavas_uretici_sinirli() {
    let mut d = DriftBuffer::new(960, 480);
    let mut out = vec![0.0f32; HOP + 1];
    let mut eksik_1s = 0;
    for tik in 0..TIK_SAYISI {
        d.push(&dolu(HOP));
        d.pull(&mut out);
        if tik == 99 {
            eksik_1s = d.eksik_sayisi();
        }
    }
    assert_eq!(d.eksik_sayisi(), eksik_1s, "ilk 1 s sonrasi bosluk olustu");
}

#[test]
fn bos_iken_sessizlik() {
    let mut d = DriftBuffer::new(960, 480);
    let mut out = vec![1.0f32; HOP];
    d.pull(&mut out);
    assert!(out.iter().all(|&x| x == 0.0));
    assert_eq!(d.doluluk(), 0);
}

#[test]
fn tek_boyutlu_cekme() {
    let mut d = DriftBuffer::new(960, 480);
    d.push(&dolu(960));
    let mut out = vec![0.0f32; 441];
    d.pull(&mut out);
    assert!(out.iter().all(|&x| x == 0.5));
    assert_eq!(d.doluluk(), 960 - 441);
}

#[test]
fn hedefe_kadar_sessiz_sonra_calar() {
    let mut d = DriftBuffer::new(960, 480);
    d.push(&dolu(480));
    let mut out = vec![1.0f32; 480];
    d.pull(&mut out);
    assert!(out.iter().all(|&x| x == 0.0));
    assert_eq!(d.doluluk(), 480);
    d.push(&dolu(480));
    d.pull(&mut out);
    assert!(out.iter().all(|&x| x == 0.5));
}

fn rampa(bas: usize, n: usize) -> Vec<f32> {
    (bas..bas + n).map(|x| x as f32).collect()
}

#[test]
fn rampa_ardisik_ve_sarma() {
    let mut d = DriftBuffer::new(960, 480);
    d.push(&rampa(1, 960));
    let mut sonraki = 961usize;
    let mut beklenen = 1.0f32;
    let boyutlar = [441usize, 519];
    for tik in 0..3000 {
        // dengeli akis: cekme once, doluluk her cekme basinda tolerans icinde
        let once = d.doluluk();
        assert!((480..=1440).contains(&once), "doluluk {once}");
        let mut out = vec![0.0f32; boyutlar[tik % 2]];
        d.pull(&mut out);
        for &x in &out {
            assert_eq!(x, beklenen);
            beklenen += 1.0;
        }
        d.push(&rampa(sonraki, HOP));
        sonraki += HOP;
    }
    assert!(beklenen > 1_000_000.0); // tampon defalarca sarildi
    assert_eq!(d.eksik_sayisi(), 0);
}

#[test]
fn tasma_en_eskiyi_atar() {
    // kapasite 2 * (960 + 480) = 2880
    let mut d = DriftBuffer::new(960, 480);
    d.push(&rampa(1, 2000));
    d.push(&rampa(2001, 1500)); // toplam 3500 -> 621..=3500 kalir
    assert_eq!(d.doluluk(), 2880);
    let mut out = vec![0.0f32; 50];
    d.pull(&mut out);
    assert_eq!(out, rampa(621, 50));

    // kapasiteden buyuk tek push: yalniz en yeni 2880 ornek
    let mut d = DriftBuffer::new(960, 480);
    d.push(&rampa(1, 5000));
    assert_eq!(d.doluluk(), 2880);
    d.pull(&mut out);
    assert_eq!(out, rampa(2121, 50));
}

#[test]
fn doluyken_yuzde_bir_atar() {
    let mut d = DriftBuffer::new(960, 480);
    d.push(&rampa(1, 2000)); // > 1440
    let mut alinan = Vec::new();
    for n in [37usize, 113, 100] {
        let mut out = vec![0.0f32; n];
        d.pull(&mut out);
        alinan.extend(out);
    }
    let mut sonraki = 1.0f32;
    let mut beklenen = Vec::new();
    for i in 1..=250 {
        if i % 100 == 0 {
            sonraki += 1.0; // bir ornek atla
        }
        beklenen.push(sonraki);
        sonraki += 1.0;
    }
    assert_eq!(alinan, beklenen);
    assert_eq!(d.doluluk(), 2000 - 252);
}

#[test]
fn azken_yuzde_bir_tekrarlar() {
    let mut d = DriftBuffer::new(960, 480);
    d.push(&rampa(1, 1000));
    let mut ilk = vec![0.0f32; 600]; // hazirlik biter, duzeltme yok, doluluk 400'e iner
    d.pull(&mut ilk);
    assert_eq!(ilk, rampa(1, 600));
    assert_eq!(d.doluluk(), 400); // < 480
    let mut alinan = Vec::new();
    for n in [37usize, 113, 100] {
        let mut out = vec![0.0f32; n];
        d.pull(&mut out);
        alinan.extend(out);
    }
    let mut sonraki = 601.0f32;
    let mut onceki = 0.0f32;
    let mut beklenen = Vec::new();
    for i in 1..=250 {
        if i % 100 == 0 {
            beklenen.push(onceki); // tekrar
        } else {
            beklenen.push(sonraki);
            onceki = sonraki;
            sonraki += 1.0;
        }
    }
    assert_eq!(alinan, beklenen);
    assert_eq!(d.doluluk(), 400 - 248);
}

#[test]
fn asma_sonrasi_hedefe_doner() {
    let mut d = DriftBuffer::new(960, 480);
    d.push(&dolu(2400));
    let mut out = vec![0.0f32; HOP];
    for _ in 0..400 {
        d.push(&dolu(HOP));
        d.pull(&mut out);
    }
    assert!(d.doluluk() <= 960, "doluluk {} > 960", d.doluluk());
}
