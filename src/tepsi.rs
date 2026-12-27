//! Windows sistem tepsisi arayüzü (`tray-icon` + `muda`), tek örnek mutex'i.
//!
//! Ses işlemez: Equalizer APO'daki `temizses.dll` satırını açar, kapatır ve gücünü değiştirir.

use crate::apo::{self, ApoDurum};
use crate::guc::Guc;
use crate::guncelleme::{self, Kayit, Surum};
use crate::vurgu;
use muda::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, TrayIconBuilder};
use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, SetTimer, TranslateMessage, MSG,
};

const YENILEME_MS: u32 = 2000;
const PASIF_RENK: [u8; 3] = [170, 170, 170];
const UYARI_RENGI: [u8; 3] = [255, 140, 0];

struct TekOrnek(HANDLE);

impl Drop for TekOrnek {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

fn tek_ornek_kilidi() -> Option<TekOrnek> {
    let ad: Vec<u16> = "Local\\TemizSes\0".encode_utf16().collect();
    unsafe {
        let h = CreateMutexW(std::ptr::null(), 0, ad.as_ptr());
        if h.is_null() {
            return None;
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            CloseHandle(h);
            return None;
        }
        Some(TekOrnek(h))
    }
}

fn nokta_parca_mesafe(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let (vx, vy) = (bx - ax, by - ay);
    let len2 = vx * vx + vy * vy;
    let t = if len2 > 0.0 {
        (((px - ax) * vx + (py - ay) * vy) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let (dx, dy) = (px - (ax + t * vx), py - (ay + t * vy));
    (dx * dx + dy * dy).sqrt()
}

/// Vurgu renginin beyaza yaklaştırılmış tonu: vurgu renkli tepsi panelinde ve
/// grimsi vurgularda da okunur kalır.
fn acik_ton(renk: [u8; 3]) -> [u8; 3] {
    renk.map(|k| (k as f32 * 0.35 + 255.0 * 0.65).round() as u8)
}

const N: u32 = 32;

/// 32x32 RGBA mikrofon simgesi; `cizgili` ise üstünde çapraz çizgi (kapalı),
/// `noktali` ise sağ altta turuncu nokta (yeni sürüm var).
fn simge_rgba(renk: [u8; 3], cizgili: bool, noktali: bool) -> Vec<u8> {
    let mut rgba = vec![0u8; (N * N * 4) as usize];
    for y in 0..N {
        for x in 0..N {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;

            // Kapsül (yuvarlatılmış dikdörtgen / çizgi parçası)
            let kapsul = nokta_parca_mesafe(px, py, 16.0, 8.5, 16.0, 15.5) - 4.5;

            // U tutucu (alt yarım çember + dikey kollar)
            let cy = 15.5;
            let r = 8.0;
            let u_halka = if py >= cy {
                (((px - 16.0).hypot(py - cy)) - r).abs() - 1.3
            } else {
                nokta_parca_mesafe(px, py, 16.0 - r, 13.0, 16.0 - r, cy)
                    .min(nokta_parca_mesafe(px, py, 16.0 + r, 13.0, 16.0 + r, cy))
                    - 1.3
            };

            // Gövde ve taban
            let govde = nokta_parca_mesafe(px, py, 16.0, 23.5, 16.0, 28.0) - 1.3;
            let taban = nokta_parca_mesafe(px, py, 10.5, 28.0, 21.5, 28.0) - 1.3;

            let dist = kapsul.min(u_halka).min(govde).min(taban);
            let mut alpha = (0.5 - dist).clamp(0.0, 1.0);
            if cizgili {
                let cizgi = nokta_parca_mesafe(px, py, 4.5, 4.5, 27.5, 27.5);
                // Çizginin iki yanında boşluk bırak ki mikrofondan ayrılsın.
                alpha = alpha.min((cizgi - 3.0).clamp(0.0, 1.0)).max((2.0 - cizgi).clamp(0.0, 1.0));
            }
            let mut renk = renk;
            if noktali {
                let nokta = (px - 25.5).hypot(py - 25.5) - 5.5;
                if nokta < 0.5 {
                    renk = UYARI_RENGI;
                }
                // Noktanın çevresinde boşluk bırak ki mikrofondan ayrılsın.
                alpha = alpha.min((nokta - 1.0).clamp(0.0, 1.0)).max((0.5 - nokta).clamp(0.0, 1.0));
            }
            let a = (alpha * 255.0).round() as u8;
            let idx = ((y * N + x) * 4) as usize;
            rgba[idx] = renk[0];
            rgba[idx + 1] = renk[1];
            rgba[idx + 2] = renk[2];
            rgba[idx + 3] = a;
        }
    }
    rgba
}

fn simge_olustur(renk: [u8; 3], cizgili: bool, noktali: bool) -> Result<Icon, tray_icon::BadIcon> {
    Icon::from_rgba(simge_rgba(renk, cizgili, noktali), N, N)
}

const GUCLER: [(Guc, &str); 4] = [
    (Guc::Otomatik, "Otomatik"),
    (Guc::Tam, "Tam"),
    (Guc::Orta, "Orta"),
    (Guc::Hafif, "Hafif"),
];

/// `Err`: menüde gösterilecek neden.
fn durum_oku() -> Result<ApoDurum, &'static str> {
    let yol = apo::config_yolu().map_err(|_| "Equalizer APO bulunamadı")?;
    let metin = std::fs::read(yol).map_err(|_| "APO ayarı okunamadı")?;
    apo::oku(&metin).ok_or("APO ayarında TemizSes satırı yok")
}

fn durum_metni(d: Result<ApoDurum, &'static str>) -> String {
    match d {
        Ok(ApoDurum { acik: true, guc }) => {
            let ad = GUCLER.iter().find(|(g, _)| *g == guc).map_or("", |(_, ad)| ad);
            format!("Açık · {ad}")
        }
        Ok(_) => "Kapalı".into(),
        Err(neden) => neden.into(),
    }
}

/// Uygulamalarda seçilecek mikrofonu söyleyen menü satırı.
fn mikrofon_metni() -> String {
    let ad = apo::config_yolu()
        .and_then(std::fs::read)
        .ok()
        .and_then(|metin| apo::mikrofon_adi(apo::cihaz_kimligi(&metin)?).ok());
    match ad {
        // Menüde tek `&` kısayol harfi sayılır.
        Some(ad) => format!("Seçilecek mikrofon: {}", ad.replace('&', "&&")),
        None => "Seçilecek mikrofon bulunamadı".into(),
    }
}

/// Sistem tepsisi uygulamasını başlatır. Başka bir örnek zaten çalışıyorsa sessizce çıkar.
pub fn calistir() -> anyhow::Result<()> {
    let Some(_kilit) = tek_ornek_kilidi() else {
        return Ok(());
    };

    let durum_ogesi = MenuItem::new("", false, None);
    let mikrofon_ogesi = MenuItem::new("", false, None);
    let acik_ogesi = CheckMenuItem::new("Açık", true, false, None);
    let guc_menusu = Submenu::new("Güç", true);
    let mut guc_ogeleri: Vec<(Guc, CheckMenuItem)> = Vec::new();
    for (g, etiket) in GUCLER {
        let oge = CheckMenuItem::new(etiket, true, false, None);
        guc_menusu.append(&oge)?;
        guc_ogeleri.push((g, oge));
    }
    let baslat_ogesi =
        CheckMenuItem::new("Windows ile başlat", true, vurgu::otomatik_baslat_acik(), None);
    let kayit = Kayit(guncelleme::ANAHTAR);
    let surum_ogesi = MenuItem::new("", false, None);
    let denetle_ogesi =
        CheckMenuItem::new("Güncellemeleri denetle (günde bir)", true, kayit.denetle(), None);
    let cikis_ogesi = MenuItem::new("Simgeyi kapat", true, None);

    let menu = Menu::new();
    menu.append(&durum_ogesi)?;
    menu.append(&mikrofon_ogesi)?;
    menu.append(&PredefinedMenuItem::separator())?;
    menu.append(&acik_ogesi)?;
    menu.append(&guc_menusu)?;
    menu.append(&baslat_ogesi)?;
    menu.append(&PredefinedMenuItem::separator())?;
    menu.append(&surum_ogesi)?;
    menu.append(&denetle_ogesi)?;
    menu.append(&PredefinedMenuItem::separator())?;
    menu.append(&cikis_ogesi)?;

    let tepsi = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_icon(simge_olustur(PASIF_RENK, true, false)?)
        .build()?;

    guncelleme::baslat();

    // Dosya APO Editor'den de değişebilir; zamanlayıcı döngüyü uyandırıp yeniden okutur.
    unsafe {
        SetTimer(std::ptr::null_mut(), 0, YENILEME_MS, None);
    }

    let menu_rx = MenuEvent::receiver();
    let mut msg: MSG = unsafe { std::mem::zeroed() };
    let mut gosterilen = None;
    loop {
        let durum = durum_oku();
        let acik = durum.is_ok_and(|d| d.acik);
        let renk = if acik { acik_ton(vurgu::vurgu_rengi()) } else { PASIF_RENK };
        let mikrofon = mikrofon_metni();
        let yeni_surum = kayit.yeni_surum(Surum::calisan());
        let yeni_gorunum = Some((durum, renk, mikrofon.clone(), yeni_surum));
        if gosterilen != yeni_gorunum {
            gosterilen = yeni_gorunum;
            mikrofon_ogesi.set_text(&mikrofon);
            let metin = durum_metni(durum);
            durum_ogesi.set_text(&metin);
            let ek = if yeni_surum.is_some() { " · yeni sürüm var" } else { "" };
            let _ = tepsi.set_tooltip(Some(format!("TemizSes — {metin}{ek}")));
            let _ = tepsi.set_icon(Some(simge_olustur(renk, !acik, yeni_surum.is_some())?));
            surum_ogesi.set_text(match yeni_surum {
                Some(s) => format!("Yeni sürüm v{s}: indirme sayfasını aç"),
                None => format!("Sürüm v{}", Surum::calisan()),
            });
            surum_ogesi.set_enabled(yeni_surum.is_some());
            acik_ogesi.set_enabled(durum.is_ok());
            guc_menusu.set_enabled(durum.is_ok());
            acik_ogesi.set_checked(acik);
            for (g, oge) in &guc_ogeleri {
                oge.set_checked(durum.is_ok_and(|d| d.guc == *g));
            }
        }

        unsafe {
            if GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) <= 0 {
                break;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        while let Ok(ev) = menu_rx.try_recv() {
            // Tıklama menü işaretini kendiliğinden çevirir; hep dosyadan yeniden çizilsin.
            gosterilen = None;
            let id = &ev.id;
            if id == cikis_ogesi.id() {
                return Ok(());
            } else if id == baslat_ogesi.id() {
                let _ = vurgu::otomatik_baslat(baslat_ogesi.is_checked());
                baslat_ogesi.set_checked(vurgu::otomatik_baslat_acik());
            } else if id == denetle_ogesi.id() {
                let _ = kayit.denetle_yaz(denetle_ogesi.is_checked());
                denetle_ogesi.set_checked(kayit.denetle());
            } else if id == surum_ogesi.id() {
                if let Some(s) = yeni_surum {
                    guncelleme::sayfayi_ac(s);
                }
            } else if let Ok(d) = durum_oku() {
                let yeni = if id == acik_ogesi.id() {
                    ApoDurum { acik: !d.acik, ..d }
                } else if let Some((g, _)) = guc_ogeleri.iter().find(|(_, oge)| oge.id() == id) {
                    ApoDurum { guc: *g, ..d }
                } else {
                    continue;
                };
                let _ = apo::uygula(yeni);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nokta_yalniz_yeni_surumde() {
        let turuncu = |rgba: Vec<u8>| rgba.chunks(4).filter(|p| p[3] == 255 && p[..3] == UYARI_RENGI).count();
        assert_eq!(turuncu(simge_rgba(PASIF_RENK, false, false)), 0);
        assert!(turuncu(simge_rgba(PASIF_RENK, false, true)) > 50);
        if let Ok(yol) = std::env::var("SIMGE_DOK") {
            let hepsi: Vec<u8> = [(false, true), (true, true), (false, false)]
                .into_iter()
                .flat_map(|(c, n)| simge_rgba([150, 200, 240], c, n))
                .collect();
            std::fs::write(yol, hepsi).unwrap();
        }
    }
}
