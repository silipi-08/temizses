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
        en_cok = en_cok.max(d.doluluk());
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
