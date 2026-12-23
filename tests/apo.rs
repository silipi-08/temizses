use temizses::apo::{cihaz_kimligi, guncelle, oku, ApoDurum};
use temizses::guc::Guc;

const GERCEK: &[u8] =
    b"Stage: capture\nDevice: {6C547319-C4EF-4E14-B3D5-5667440CB4A5}\nVSTPlugin: Library temizses.dll\r\n";

fn d(acik: bool, guc: Guc) -> ApoDurum {
    ApoDurum { acik, guc }
}

#[test]
fn gercek_config_acik_otomatik() {
    assert_eq!(oku(GERCEK), Some(d(true, Guc::Otomatik)));
}

#[test]
fn her_durum_yazilip_geri_okunur_ve_baslangica_doner() {
    for guc in [Guc::Otomatik, Guc::Tam, Guc::Orta, Guc::Hafif] {
        for acik in [true, false] {
            let yeni = guncelle(GERCEK, d(acik, guc)).unwrap();
            assert_eq!(oku(&yeni), Some(d(acik, guc)));
            assert_eq!(guncelle(&yeni, d(true, Guc::Otomatik)).unwrap(), GERCEK);
        }
    }
}

#[test]
fn diger_satirlar_ve_satir_sonlari_korunur() {
    let giris = b"# not \xfc\r\nPreamp: -3 dB\nVSTPlugin: Library \"C:\\x y\\TemizSes.dll\" \"Guc\" 0.5\r\nVSTPlugin: Library baska.dll\nInclude: a.txt";
    let cikti = guncelle(giris, d(false, Guc::Tam)).unwrap();
    assert_eq!(
        cikti,
        b"# not \xfc\r\nPreamp: -3 dB\n# VSTPlugin: Library \"C:\\x y\\TemizSes.dll\" \"Guc\" 1\r\nVSTPlugin: Library baska.dll\nInclude: a.txt"
    );
}

#[test]
fn tirnaksiz_parametre_ve_sifir_guc() {
    assert_eq!(oku(b"VSTPlugin: Library temizses.dll Guc 0.25"), Some(d(true, Guc::Hafif)));
    assert_eq!(oku(b"VSTPlugin: Library temizses.dll \"Guc\" 0"), Some(d(false, Guc::Otomatik)));
}

#[test]
fn etkin_satir_varken_yorumlu_satira_dokunulmaz() {
    let giris = b"#VSTPlugin: Library temizses.dll \"Guc\" 1\nVSTPlugin: Library temizses.dll\n";
    assert_eq!(oku(giris), Some(d(true, Guc::Otomatik)));
    assert_eq!(
        guncelle(giris, d(true, Guc::Orta)).unwrap(),
        b"#VSTPlugin: Library temizses.dll \"Guc\" 1\nVSTPlugin: Library temizses.dll \"Guc\" 0.5\n"
    );
}

#[test]
fn satir_yoksa_uydurulmaz() {
    assert_eq!(oku(b"Preamp: 0 dB\n"), None);
    assert_eq!(guncelle(b"Preamp: 0 dB\n", d(true, Guc::Tam)), None);
}

#[test]
fn cihaz_kimligi_temizses_satirinin_ustundeki_device_satirindan_gelir() {
    let metin = b"Device: {AAA}\r\nPreamp: 0 dB\r\nDevice: Mikrofon {BBB}\r\nVSTPlugin: Library temizses.dll\r\nDevice: {CCC}\r\n";
    assert_eq!(cihaz_kimligi(metin), Some("{BBB}"));
    let kapali = b"Device: {BBB}\n# VSTPlugin: Library temizses.dll\nDevice: {CCC}\n";
    assert_eq!(cihaz_kimligi(kapali), Some("{BBB}"));
    assert_eq!(cihaz_kimligi(b"Device: all\nVSTPlugin: Library temizses.dll\n"), None);
    assert_eq!(cihaz_kimligi(b"Device: {AAA}\n"), None);
}
