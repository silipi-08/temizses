//! Equalizer APO `config.txt` içindeki TemizSes satırını okur ve günceller.
//!
//! APO dosyayı izler; kaydedilen değişiklik yeniden başlatmadan uygulanır.
//! Kapalı durum, satırın başına `#` konarak yazılır; güç değeri satırda kalır.

use crate::guc::Guc;
use crate::vst2::{param_to_mod, Mod};
use std::io;
use std::path::PathBuf;
use winreg::enums::HKEY_LOCAL_MACHINE;
use winreg::RegKey;

const DLL: &str = "temizses.dll";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ApoDurum {
    pub acik: bool,
    pub guc: Guc,
}

/// APO'nun kayıt defterindeki `ConfigPath` klasöründeki `config.txt`.
pub fn config_yolu() -> io::Result<PathBuf> {
    let klasor: String = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(r"SOFTWARE\EqualizerAPO")?
        .get_value("ConfigPath")?;
    Ok(PathBuf::from(klasor).join("config.txt"))
}

struct Satir<'a> {
    yorumlu: bool,
    /// `VSTPlugin: ... temizses.dll` (varsa kapanış tırnağıyla); parametreler hariç.
    bas: &'a str,
    parametreler: &'a str,
}

fn satir_coz(satir: &[u8]) -> Option<Satir<'_>> {
    let s = std::str::from_utf8(satir).ok()?.trim();
    let govde = s.trim_start_matches('#').trim_start();
    let kucuk = govde.to_ascii_lowercase();
    if !kucuk.starts_with("vstplugin:") {
        return None;
    }
    let mut son = kucuk.find(DLL)? + DLL.len();
    if govde[son..].starts_with('"') {
        son += 1;
    }
    Some(Satir {
        yorumlu: s.starts_with('#'),
        bas: &govde[..son],
        parametreler: &govde[son..],
    })
}

fn satir_durumu(s: &Satir) -> ApoDurum {
    let mut parcalar = s.parametreler.split_whitespace();
    let deger = parcalar
        .find(|p| p.trim_matches('"').eq_ignore_ascii_case("guc"))
        .and_then(|_| parcalar.next())
        .and_then(|v| v.trim_matches('"').parse::<f32>().ok())
        .unwrap_or(0.75);
    match param_to_mod(deger) {
        Mod::Kapali => ApoDurum { acik: false, guc: Guc::Otomatik },
        Mod::Aktif(guc) => ApoDurum { acik: !s.yorumlu, guc },
    }
}

/// Etkin TemizSes satırı varsa onun, yoksa `#` ile kapatılmış satırın durumu.
pub fn oku(metin: &[u8]) -> Option<ApoDurum> {
    let satirlar: Vec<Satir> = metin.split(|b| *b == b'\n').filter_map(satir_coz).collect();
    satirlar
        .iter()
        .find(|s| !s.yorumlu)
        .or_else(|| satirlar.first())
        .map(satir_durumu)
}

/// TemizSes satırının bağlı olduğu `Device:` satırındaki cihaz kimliği (`{...}`).
pub fn cihaz_kimligi(metin: &[u8]) -> Option<&str> {
    let mut kimlik = None;
    let mut sonuc = None;
    for ham in metin.split(|b| *b == b'\n') {
        if let Some(s) = satir_coz(ham) {
            if !s.yorumlu {
                return kimlik;
            }
            sonuc = sonuc.or(kimlik);
        } else if let Some(d) = std::str::from_utf8(ham).ok().and_then(|s| s.trim().strip_prefix("Device:")) {
            kimlik = d.find('{').and_then(|b| d[b..].find('}').map(|s| &d[b..=b + s]));
        }
    }
    sonuc
}

/// Mikrofonun Windows'ta ve uygulamaların listesinde görünen tam adı.
pub fn mikrofon_adi(kimlik: &str) -> io::Result<String> {
    let ozellikler = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(format!(
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\MMDevices\Audio\Capture\{kimlik}\Properties"
    ))?;
    let ad: String = ozellikler.get_value("{a45c254e-df1c-4efd-8020-67d146a850e0},2")?;
    let surucu: String = ozellikler.get_value("{b3f8fa53-0004-438e-9003-51a46e139bfc},6")?;
    Ok(format!("{ad} ({surucu})"))
}

/// Yalnız TemizSes satırlarını değiştirir (etkin satır varsa yalnız etkinleri).
/// Diğer satırlar bayt bayt korunur. TemizSes satırı yoksa `None`.
pub fn guncelle(metin: &[u8], yeni: ApoDurum) -> Option<Vec<u8>> {
    oku(metin)?;
    let etkin_var = metin
        .split(|b| *b == b'\n')
        .filter_map(satir_coz)
        .any(|s| !s.yorumlu);
    let parametre = match yeni.guc {
        Guc::Otomatik => "",
        Guc::Tam => " \"Guc\" 1",
        Guc::Orta => " \"Guc\" 0.5",
        Guc::Hafif => " \"Guc\" 0.25",
    };
    let mut cikti = Vec::with_capacity(metin.len() + 16);
    for ham in metin.split_inclusive(|b| *b == b'\n') {
        match satir_coz(ham) {
            Some(s) if s.yorumlu != etkin_var => {
                if !yeni.acik {
                    cikti.extend_from_slice(b"# ");
                }
                cikti.extend_from_slice(s.bas.as_bytes());
                cikti.extend_from_slice(parametre.as_bytes());
                let son = ham.iter().rposition(|b| !matches!(b, b'\r' | b'\n')).map_or(0, |i| i + 1);
                cikti.extend_from_slice(&ham[son..]);
            }
            _ => cikti.extend_from_slice(ham),
        }
    }
    Some(cikti)
}

/// Dosyayı yerinde günceller (yeniden adlandırma dosyanın izinlerini değiştirirdi).
pub fn uygula(yeni: ApoDurum) -> io::Result<()> {
    let yol = config_yolu()?;
    let metin = std::fs::read(&yol)?;
    let cikti = guncelle(&metin, yeni)
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "TemizSes satırı yok"))?;
    if cikti != metin {
        std::fs::write(&yol, cikti)?;
    }
    Ok(())
}
