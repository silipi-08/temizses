//! Günde bir kez GitHub'da yeni sürüm arar. Yalnız haber verir; hiçbir şey indirmez ya da kurmaz.

use anyhow::{bail, Context, Result};
use std::ffi::c_void;
use std::io;
use std::ptr::{null, null_mut};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use windows_sys::Win32::Networking::WinHttp::*;
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use winreg::enums::HKEY_CURRENT_USER;
use winreg::RegKey;

const SUNUCU: &str = "github.com";
const SON_YAYIN_YOLU: &str = "/silipi-08/temizses/releases/latest";
const ETIKET_ONEKI: &str = "https://github.com/silipi-08/temizses/releases/tag/v";

/// HKCU altındaki kayıt yeri.
pub const ANAHTAR: &str = r"Software\TemizSes";
const SON_KONTROL: &str = "GuncellemeSonKontrol";
const BULUNAN: &str = "GuncellemeBulunan";
const DENETLE: &str = "GuncellemeDenetle";

const GUN_SN: u64 = 24 * 60 * 60;
const YOKLAMA: Duration = Duration::from_secs(60);
const HATA_BEKLEME: Duration = Duration::from_secs(60 * 60);
const ZAMAN_ASIMI_MS: i32 = 15_000;

/// `major.minor.patch`; alan sırası karşılaştırmayı da verir.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Surum(pub u32, pub u32, pub u32);

impl std::fmt::Display for Surum {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

impl Surum {
    /// Yalnız `1.2.3` biçimi; ön sürüm ekleri ve başka her şey `None`.
    pub fn coz(s: &str) -> Option<Surum> {
        let mut p = s.split('.').map(|x| {
            let rakam = !x.is_empty() && x.bytes().all(|b| b.is_ascii_digit());
            rakam.then(|| x.parse::<u32>().ok()).flatten()
        });
        let surum = Surum(p.next()??, p.next()??, p.next()??);
        p.next().is_none().then_some(surum)
    }

    pub fn calisan() -> Surum {
        Surum::coz(env!("CARGO_PKG_VERSION")).expect("paket sürümü x.y.z")
    }
}

/// `releases/latest` yönlendirmesinin gösterdiği sürüm.
pub fn konumdan_surum(konum: &str) -> Option<Surum> {
    Surum::coz(konum.strip_prefix(ETIKET_ONEKI)?)
}

/// Hiç bakılmadıysa, bir gün geçtiyse ya da saat geri alındıysa `true`.
pub fn kontrol_zamani(son: Option<u64>, simdi: u64) -> bool {
    son.is_none_or(|s| simdi < s || simdi - s >= GUN_SN)
}

/// Kontrolün kalıcı durumu. `yol`: HKCU alt anahtarı.
pub struct Kayit<'a>(pub &'a str);

impl Kayit<'_> {
    fn oku<T: winreg::types::FromRegValue>(&self, ad: &str) -> Option<T> {
        RegKey::predef(HKEY_CURRENT_USER).open_subkey(self.0).ok()?.get_value(ad).ok()
    }

    fn yaz<T: winreg::types::ToRegValue>(&self, ad: &str, deger: &T) -> io::Result<()> {
        RegKey::predef(HKEY_CURRENT_USER).create_subkey(self.0)?.0.set_value(ad, deger)
    }

    /// Varsayılan açık.
    pub fn denetle(&self) -> bool {
        self.oku::<u32>(DENETLE) != Some(0)
    }

    pub fn denetle_yaz(&self, acik: bool) -> io::Result<()> {
        self.yaz(DENETLE, &(acik as u32))
    }

    /// Son kontrolde bulunan sürüm çalışandan yeniyse onu döndürür.
    pub fn yeni_surum(&self, calisan: Surum) -> Option<Surum> {
        if !self.denetle() {
            return None;
        }
        Surum::coz(&self.oku::<String>(BULUNAN)?).filter(|s| *s > calisan)
    }

    /// Zamanı geldiyse `getir` ile bakar ve sonucu yazar. Hatada kayıt değişmez.
    pub fn gerekirse_bak(&self, simdi: u64, getir: impl FnOnce() -> Result<Surum>) -> Result<()> {
        if self.denetle() && kontrol_zamani(self.oku(SON_KONTROL), simdi) {
            let surum = getir()?;
            self.yaz(BULUNAN, &surum.to_string())?;
            self.yaz(SON_KONTROL, &simdi)?;
        }
        Ok(())
    }
}

/// Arka planda günde bir kontrol; ağ yoksa bir saat sonra yeniden dener.
pub fn baslat() {
    std::thread::spawn(|| loop {
        let simdi = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let bekle = match Kayit(ANAHTAR).gerekirse_bak(simdi, son_yayin) {
            Ok(()) => YOKLAMA,
            Err(_) => HATA_BEKLEME,
        };
        std::thread::sleep(bekle);
    });
}

/// Sürümün indirme sayfasını varsayılan tarayıcıda açar.
pub fn sayfayi_ac(surum: Surum) {
    let adres = genis(&format!("{ETIKET_ONEKI}{surum}"));
    let eylem = genis("open");
    unsafe {
        ShellExecuteW(null_mut(), eylem.as_ptr(), adres.as_ptr(), null(), null(), SW_SHOWNORMAL);
    }
}

fn genis(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

struct Tutamac(*mut c_void);

impl Tutamac {
    fn yeni(h: *mut c_void) -> Result<Tutamac> {
        if h.is_null() {
            return Err(io::Error::last_os_error().into());
        }
        Ok(Tutamac(h))
    }
}

impl Drop for Tutamac {
    fn drop(&mut self) {
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}

fn dogrula(sonuc: i32) -> Result<()> {
    if sonuc == 0 {
        return Err(io::Error::last_os_error().into());
    }
    Ok(())
}

/// GitHub'daki son sürüm. `releases/latest` yönlendirmesi izlenmeden okunur, gövde indirilmez.
pub fn son_yayin() -> Result<Surum> {
    let mut konum = [0u16; 512];
    let mut bayt = std::mem::size_of_val(&konum) as u32;
    unsafe {
        let oturum = Tutamac::yeni(WinHttpOpen(
            genis("TemizSes").as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        ))?;
        dogrula(WinHttpSetTimeouts(
            oturum.0,
            ZAMAN_ASIMI_MS,
            ZAMAN_ASIMI_MS,
            ZAMAN_ASIMI_MS,
            ZAMAN_ASIMI_MS,
        ))?;
        let baglanti = Tutamac::yeni(WinHttpConnect(oturum.0, genis(SUNUCU).as_ptr(), 443, 0))?;
        let istek = Tutamac::yeni(WinHttpOpenRequest(
            baglanti.0,
            genis("HEAD").as_ptr(),
            genis(SON_YAYIN_YOLU).as_ptr(),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        let izleme = WINHTTP_OPTION_REDIRECT_POLICY_NEVER;
        dogrula(WinHttpSetOption(
            istek.0,
            WINHTTP_OPTION_REDIRECT_POLICY,
            &izleme as *const u32 as *const c_void,
            std::mem::size_of_val(&izleme) as u32,
        ))?;
        dogrula(WinHttpSendRequest(istek.0, null(), 0, null(), 0, 0, 0))?;
        dogrula(WinHttpReceiveResponse(istek.0, null_mut()))?;
        dogrula(WinHttpQueryHeaders(
            istek.0,
            WINHTTP_QUERY_LOCATION,
            null(),
            konum.as_mut_ptr() as *mut c_void,
            &mut bayt,
            null_mut(),
        ))
        .context("yönlendirme yok")?;
    }
    let konum = String::from_utf16_lossy(&konum[..bayt as usize / 2]);
    match konumdan_surum(&konum) {
        Some(s) => Ok(s),
        None => bail!("beklenmeyen yönlendirme: {konum}"),
    }
}
