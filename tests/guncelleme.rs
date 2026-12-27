use std::cell::Cell;
use temizses::guncelleme::{konumdan_surum, kontrol_zamani, son_yayin, Kayit, Surum};
use winreg::enums::HKEY_CURRENT_USER;
use winreg::RegKey;

const GUN: u64 = 86_400;

#[test]
fn surum_cozumu_ve_sirasi() {
    assert_eq!(Surum::coz("0.2.0"), Some(Surum(0, 2, 0)));
    for bozuk in ["", "0.2", "0.2.0.1", "v0.2.0", "0.2.0-beta", "0.+2.0", "0..0", "0.2.99999999999"] {
        assert_eq!(Surum::coz(bozuk), None, "{bozuk}");
    }
    assert!(Surum(0, 10, 0) > Surum(0, 9, 9));
    assert_eq!(Surum::calisan().to_string(), env!("CARGO_PKG_VERSION"));
}

#[test]
fn yalniz_kendi_depomuzun_etiketi() {
    let kok = "https://github.com/silipi-08/temizses/releases";
    assert_eq!(konumdan_surum(&format!("{kok}/tag/v0.3.1")), Some(Surum(0, 3, 1)));
    assert_eq!(konumdan_surum(kok), None);
    assert_eq!(konumdan_surum(&format!("{kok}/tag/v0.3.1/../x")), None);
    assert_eq!(konumdan_surum("https://example.com/silipi-08/temizses/releases/tag/v9.0.0"), None);
}

#[test]
fn gunde_bir() {
    assert!(kontrol_zamani(None, 5));
    assert!(!kontrol_zamani(Some(1000), 1000 + GUN - 1));
    assert!(kontrol_zamani(Some(1000), 1000 + GUN));
    assert!(kontrol_zamani(Some(1000), 999), "saat geri alınmış");
}

#[test]
fn kontrol_akisi() {
    const YOL: &str = r"Software\TemizSesTestGuncelleme";
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let _ = hkcu.delete_subkey_all(YOL);
    let k = Kayit(YOL);
    let calisan = Surum(0, 2, 0);
    let istek = Cell::new(0);
    let getir = |s: Surum| {
        istek.set(istek.get() + 1);
        Ok(s)
    };

    // Hata kaydı ilerletmez; sonraki deneme yeniden bakar.
    assert!(k.gerekirse_bak(1000, || anyhow::bail!("ağ yok")).is_err());
    assert_eq!(k.yeni_surum(calisan), None);
    k.gerekirse_bak(1001, || getir(Surum(0, 3, 0))).unwrap();
    assert_eq!(k.yeni_surum(calisan), Some(Surum(0, 3, 0)));

    // Aynı gün ikinci istek yok; ertesi gün var.
    k.gerekirse_bak(1001 + GUN - 1, || getir(Surum(9, 0, 0))).unwrap();
    assert_eq!(istek.get(), 1);
    k.gerekirse_bak(1001 + GUN, || getir(Surum(0, 4, 0))).unwrap();
    assert_eq!((istek.get(), k.yeni_surum(calisan)), (2, Some(Surum(0, 4, 0))));

    // Güncelleyince uyarı kalkar.
    assert_eq!(k.yeni_surum(Surum(0, 4, 0)), None);

    // Kapalıyken ne istek ne uyarı.
    k.denetle_yaz(false).unwrap();
    k.gerekirse_bak(1001 + 9 * GUN, || getir(Surum(9, 0, 0))).unwrap();
    assert_eq!((istek.get(), k.yeni_surum(calisan)), (2, None));
    hkcu.delete_subkey_all(YOL).unwrap();
}

/// Ağ ister: `cargo test --test guncelleme -- --ignored`
#[test]
#[ignore]
fn github_son_yayin() {
    assert!(son_yayin().unwrap() >= Surum(0, 2, 0));
}
