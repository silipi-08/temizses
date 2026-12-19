use std::path::PathBuf;
use temizses::ayarlar::{yukle, Ayarlar};
use temizses::guc::Guc;

/// Her test için benzersiz geçici klasör; Drop ile silinir.
struct Gecici(PathBuf);

impl Gecici {
    fn yeni(ad: &str) -> Gecici {
        let d = std::env::temp_dir().join(format!("temizses-test-{}-{}", ad, std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Gecici(d)
    }
    fn yol(&self) -> PathBuf {
        self.0.join("ayarlar.toml")
    }
}

impl Drop for Gecici {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn gidis_donus() {
    let g = Gecici::yeni("gidis");
    let a = Ayarlar {
        mikrofon: Some("Mikrofon (Realtek)".to_string()),
        guc: Guc::Orta,
        acik: false,
        windows_ile_baslat: true,
    };
    // Ana klasör yokken de yazabilmeli.
    let yol = g.0.join("alt").join("ayarlar.toml");
    a.kaydet(&yol).unwrap();
    assert_eq!(yukle(&yol), a);
    assert!(!yol.with_extension("toml.tmp").exists());
    assert!(std::fs::read_to_string(&yol).unwrap().contains("guc = \"orta\""));
}

#[test]
fn dosya_yoksa_varsayilan() {
    let g = Gecici::yeni("yok");
    let a = yukle(&g.yol());
    assert_eq!(a, Ayarlar::default());
    assert_eq!(a.mikrofon, None);
    assert_eq!(a.guc, Guc::Otomatik);
    assert!(a.acik);
    assert!(!a.windows_ile_baslat);
    assert!(!g.yol().exists(), "yoksa yazılmamalı");
}

#[test]
fn bozuk_dosya_varsayilan() {
    let g = Gecici::yeni("bozuk");
    std::fs::write(g.yol(), "bu ][ toml değil = = \n{{{").unwrap();
    assert_eq!(yukle(&g.yol()), Ayarlar::default());
    // Dosya varsayılanlarla yeniden yazılmış olmalı.
    assert_eq!(yukle(&g.yol()), Ayarlar::default());
    let icerik = std::fs::read_to_string(g.yol()).unwrap();
    assert!(icerik.contains("guc = \"otomatik\""), "{icerik}");
}

#[test]
fn utf8_olmayan_dosya_bozuk_sayilir() {
    let g = Gecici::yeni("utf8");
    std::fs::write(g.yol(), [0xff, 0xfe, 0x00, 0x80]).unwrap();
    assert_eq!(yukle(&g.yol()), Ayarlar::default());
    assert!(std::fs::read_to_string(g.yol()).is_ok(), "yeniden yazılmalı");
}

#[test]
fn eksik_anahtar_digerlerini_korur() {
    let g = Gecici::yeni("kismi");
    std::fs::write(g.yol(), "guc = \"hafif\"\nacik = false\n").unwrap();
    let a = yukle(&g.yol());
    assert_eq!(a.guc, Guc::Hafif);
    assert!(!a.acik);
    assert_eq!(a.mikrofon, None);
    assert!(!a.windows_ile_baslat);
}
