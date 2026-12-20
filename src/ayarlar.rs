use crate::guc::Guc;
use serde::{Deserialize, Serialize};
use std::io;
use std::path::{Path, PathBuf};

/// Kalıcı kullanıcı ayarları (`%APPDATA%\TemizSes\ayarlar.toml`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ayarlar {
    pub mikrofon: Option<String>,
    pub guc: Guc,
    pub acik: bool,
    pub windows_ile_baslat: bool,
}

impl Default for Ayarlar {
    fn default() -> Self {
        Ayarlar {
            mikrofon: None,
            guc: Guc::Otomatik,
            acik: true,
            windows_ile_baslat: false,
        }
    }
}

/// `%APPDATA%\TemizSes\ayarlar.toml`; APPDATA tanımsızsa `None`.
pub fn varsayilan_yol() -> Option<PathBuf> {
    let appdata = std::env::var_os("APPDATA")?;
    Some(PathBuf::from(appdata).join("TemizSes").join("ayarlar.toml"))
}

/// Dosya yoksa veya geçici olarak okunamıyorsa varsayılanlar döner (dosya ezilmez).
/// Bozuk UTF-8 / TOML dosyada varsayılanlar döner ve dosya yeniden yazılır. Asla panik etmez.
pub fn yukle(yol: &Path) -> Ayarlar {
    let bytes = match std::fs::read(yol) {
        Ok(b) => b,
        Err(_) => return Ayarlar::default(),
    };
    match std::str::from_utf8(&bytes)
        .ok()
        .and_then(|s| toml::from_str::<Ayarlar>(s).ok())
    {
        Some(a) => a,
        None => bozuk(yol),
    }
}

fn bozuk(yol: &Path) -> Ayarlar {
    let a = Ayarlar::default();
    let _ = a.kaydet(yol); // yazılamıyorsa da çökme
    a
}

impl Ayarlar {
    /// Üst klasörü yoksa oluşturur; `.tmp` dosyasına yazıp üstüne yeniden adlandırır.
    pub fn kaydet(&self, yol: &Path) -> io::Result<()> {
        if let Some(ust) = yol.parent() {
            if !ust.as_os_str().is_empty() {
                std::fs::create_dir_all(ust)?;
            }
        }
        let metin = toml::to_string_pretty(self)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        let mut tmp = yol.as_os_str().to_owned();
        tmp.push(format!(".{}.tmp", std::process::id()));
        let tmp = PathBuf::from(tmp);
        std::fs::write(&tmp, metin)?;
        std::fs::rename(&tmp, yol).inspect_err(|_| {
            let _ = std::fs::remove_file(&tmp);
        })
    }
}
