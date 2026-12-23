//! Windows vurgu rengi ve "Windows ile başlat" (HKCU Run) yardımcıları.

use std::io;
use std::path::Path;
use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE};
use winreg::RegKey;

pub const VARSAYILAN_VURGU: [u8; 3] = [0, 120, 215];
const RUN_ANAHTARI: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const DEGER_ADI: &str = "TemizSes";

/// Windows `DWM\AccentColor` DWORD (ABGR) değerini `[R, G, B]` olarak çözer.
pub fn abgr_to_rgb(abgr: u32) -> [u8; 3] {
    [
        (abgr & 0xFF) as u8,
        ((abgr >> 8) & 0xFF) as u8,
        ((abgr >> 16) & 0xFF) as u8,
    ]
}

/// Sistem vurgu rengini `[R, G, B]` olarak okur; okunamazsa `[0, 120, 215]` döner.
pub fn vurgu_rengi() -> [u8; 3] {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let Ok(dwm) = hkcu.open_subkey_with_flags(r"Software\Microsoft\Windows\DWM", KEY_READ) else {
        return VARSAYILAN_VURGU;
    };
    let Ok(abgr) = dwm.get_value::<u32, _>("AccentColor") else {
        return VARSAYILAN_VURGU;
    };
    abgr_to_rgb(abgr)
}

/// Verilen HKCU alt anahtarında `TemizSes` otomatik başlatma değerini yazar veya siler.
pub fn otomatik_baslat_anahtarda(yol: &str, acik: bool, exe: &Path) -> io::Result<()> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    if acik {
        let (anahtar, _) = hkcu.create_subkey(yol)?;
        let komut = format!("\"{}\"", exe.display());
        anahtar.set_value(DEGER_ADI, &komut)?;
    } else if let Ok(anahtar) = hkcu.open_subkey_with_flags(yol, KEY_SET_VALUE) {
        match anahtar.delete_value(DEGER_ADI) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// Run kaydı bu exe'yi gösteriyorsa `true`.
pub fn otomatik_baslat_acik() -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(RUN_ANAHTARI, KEY_READ)
        .and_then(|k| k.get_value::<String, _>(DEGER_ADI))
        .is_ok_and(|v| v.eq_ignore_ascii_case(&format!("\"{}\"", exe.display())))
}

/// `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` altındaki `TemizSes` değerini günceller.
pub fn otomatik_baslat(acik: bool) -> io::Result<()> {
    let exe = std::env::current_exe()?;
    otomatik_baslat_anahtarda(RUN_ANAHTARI, acik, &exe)
}
