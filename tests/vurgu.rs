use std::path::Path;
use temizses::vurgu::{abgr_to_rgb, otomatik_baslat_anahtarda};
use winreg::enums::{HKEY_CURRENT_USER, KEY_READ};
use winreg::RegKey;

#[test]
fn vurgu_abgr_cozumu() {
    assert_eq!(abgr_to_rgb(0xFFD77800), [0, 120, 215]);
}

#[test]
fn otomatik_baslat_degeri() {
    const TEST_ANAHTAR: &str = r"Software\TemizSesTest";
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let _ = hkcu.delete_subkey_all(TEST_ANAHTAR);

    let exe = Path::new(r"D:\temizses\target\release\temizses.exe");
    otomatik_baslat_anahtarda(TEST_ANAHTAR, true, exe).unwrap();

    let k = hkcu.open_subkey_with_flags(TEST_ANAHTAR, KEY_READ).unwrap();
    let val: String = k.get_value("TemizSes").unwrap();
    assert_eq!(val, "\"D:\\temizses\\target\\release\\temizses.exe\"");
    drop(k);

    otomatik_baslat_anahtarda(TEST_ANAHTAR, false, exe).unwrap();
    let k = hkcu.open_subkey_with_flags(TEST_ANAHTAR, KEY_READ).unwrap();
    assert!(k.get_value::<String, _>("TemizSes").is_err());
    drop(k);

    // İkinci kez kapatmak hata vermemeli.
    otomatik_baslat_anahtarda(TEST_ANAHTAR, false, exe).unwrap();

    hkcu.delete_subkey_all(TEST_ANAHTAR).unwrap();
}
