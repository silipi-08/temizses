//! Windows sistem tepsisi arayüzü (`tray-icon` + `muda`), tek örnek mutex'i.

use crate::ayarlar::{self, Ayarlar};
use crate::cihaz;
use crate::guc::Guc;
use crate::ses::{self, Durum, Komut};
use crate::vurgu;
use muda::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use std::time::{Duration, Instant};
use tray_icon::{Icon, TrayIconBuilder};
use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, PeekMessageW, PostQuitMessage, TranslateMessage, MSG, PM_REMOVE, WM_QUIT,
};

const PASIF_RENK: [u8; 3] = [140, 140, 140];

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

fn durum_metni(d: Durum) -> &'static str {
    match d {
        Durum::Calisiyor => "Çalışıyor",
        Durum::Kapali => "Kapalı",
        Durum::MikrofonYok => "Mikrofon yok",
        Durum::CableYok => "VB-Cable bulunamadı",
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

/// 32x32 RGBA mikrofon simgesi.
pub fn simge_olustur(renk: [u8; 3]) -> Result<Icon, tray_icon::BadIcon> {
    const N: u32 = 32;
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
            let alpha = (0.5 - dist).clamp(0.0, 1.0);
            let a = (alpha * 255.0).round() as u8;
            let idx = ((y * N + x) * 4) as usize;
            rgba[idx] = renk[0];
            rgba[idx + 1] = renk[1];
            rgba[idx + 2] = renk[2];
            rgba[idx + 3] = a;
        }
    }
    Icon::from_rgba(rgba, N, N)
}

fn ayarlari_kaydet(ayar: &Ayarlar) {
    if let Some(yol) = ayarlar::varsayilan_yol() {
        if let Err(e) = ayar.kaydet(&yol) {
            eprintln!("ayarlar kaydedilemedi: {e}");
        }
    }
}

fn mic_menusunu_doldur(
    mic_menusu: &Submenu,
    liste: &[String],
    secili_mic: Option<&str>,
) -> anyhow::Result<Vec<(String, CheckMenuItem)>> {
    while mic_menusu.remove_at(0).is_some() {}
    let mut ogeler = Vec::new();
    for ad in liste {
        let secili = secili_mic == Some(ad.as_str());
        let oge = CheckMenuItem::new(ad, true, secili, None);
        mic_menusu.append(&oge)?;
        ogeler.push((ad.clone(), oge));
    }
    if ogeler.is_empty() {
        let yok = MenuItem::new("Mikrofon bulunamadı", false, None);
        mic_menusu.append(&yok)?;
    }
    Ok(ogeler)
}

/// Sistem tepsisi uygulamasını başlatır. Başka bir örnek zaten çalışıyorsa sessizce çıkar.
pub fn calistir() -> anyhow::Result<()> {
    let Some(_kilit) = tek_ornek_kilidi() else {
        return Ok(());
    };

    let mut ayar = ayarlar::varsayilan_yol()
        .map(|y| ayarlar::yukle(&y))
        .unwrap_or_default();

    if ayar.windows_ile_baslat {
        let _ = vurgu::otomatik_baslat(true);
    }

    let vurgu_renk = vurgu::vurgu_rengi();
    let aktif_simge = simge_olustur(vurgu_renk)?;
    let pasif_simge = simge_olustur(PASIF_RENK)?;

    let (komut_tx, durum_rx) = ses::baslat(ayar.mikrofon.clone(), ayar.guc, ayar.acik);

    let baslangic_durum = if ayar.acik {
        Durum::Calisiyor
    } else {
        Durum::Kapali
    };
    let durum_ogesi = MenuItem::new(durum_metni(baslangic_durum), false, None);
    let acik_ogesi = CheckMenuItem::new("Açık", true, ayar.acik, None);

    let mut mic_adlari = cihaz::mikrofonlar();
    let mic_menusu = Submenu::new("Mikrofon", true);
    let mut mic_ogeleri = mic_menusunu_doldur(&mic_menusu, &mic_adlari, ayar.mikrofon.as_deref())?;
    let mut son_mic_kontrol = Instant::now();

    let guc_menusu = Submenu::new("Güç", true);
    let guc_tanimlari = [
        (Guc::Otomatik, "Otomatik"),
        (Guc::Tam, "Tam"),
        (Guc::Orta, "Orta"),
        (Guc::Hafif, "Hafif"),
    ];
    let mut guc_ogeleri: Vec<(Guc, CheckMenuItem)> = Vec::new();
    for (g, etiket) in guc_tanimlari {
        let oge = CheckMenuItem::new(etiket, true, ayar.guc == g, None);
        guc_menusu.append(&oge)?;
        guc_ogeleri.push((g, oge));
    }

    let baslat_ogesi = CheckMenuItem::new("Windows ile başlat", true, ayar.windows_ile_baslat, None);
    let cikis_ogesi = MenuItem::new("Çıkış", true, None);

    let menu = Menu::new();
    menu.append(&durum_ogesi)?;
    menu.append(&PredefinedMenuItem::separator())?;
    menu.append(&acik_ogesi)?;
    menu.append(&mic_menusu)?;
    menu.append(&guc_menusu)?;
    menu.append(&baslat_ogesi)?;
    menu.append(&PredefinedMenuItem::separator())?;
    menu.append(&cikis_ogesi)?;

    let tepsi = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip(format!("TemizSes — {}", durum_metni(baslangic_durum)))
        .with_icon(if ayar.acik {
            aktif_simge.clone()
        } else {
            pasif_simge.clone()
        })
        .build()?;

    let menu_rx = MenuEvent::receiver();
    let mut msg: MSG = unsafe { std::mem::zeroed() };
    let mut cikiliyor = false;

    while !cikiliyor {
        unsafe {
            while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_QUIT {
                    cikiliyor = true;
                    break;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        if cikiliyor {
            break;
        }

        while let Ok(d) = durum_rx.try_recv() {
            let metin = durum_metni(d);
            durum_ogesi.set_text(metin);
            let _ = tepsi.set_tooltip(Some(format!("TemizSes — {metin}")));
            let simge = if d == Durum::Calisiyor {
                aktif_simge.clone()
            } else {
                pasif_simge.clone()
            };
            let _ = tepsi.set_icon(Some(simge));
        }

        while let Ok(ev) = menu_rx.try_recv() {
            let id = &ev.id;
            if id == acik_ogesi.id() {
                ayar.acik = acik_ogesi.is_checked();
                let _ = komut_tx.send(if ayar.acik { Komut::Ac } else { Komut::Kapat });
                ayarlari_kaydet(&ayar);
            } else if id == baslat_ogesi.id() {
                let yeni = baslat_ogesi.is_checked();
                match vurgu::otomatik_baslat(yeni) {
                    Ok(()) => {
                        ayar.windows_ile_baslat = yeni;
                        ayarlari_kaydet(&ayar);
                    }
                    Err(e) => {
                        eprintln!("otomatik başlatma değiştirilemedi: {e}");
                        baslat_ogesi.set_checked(ayar.windows_ile_baslat);
                    }
                }
            } else if id == cikis_ogesi.id() {
                let _ = komut_tx.send(Komut::Cik);
                unsafe {
                    PostQuitMessage(0);
                }
            } else if let Some((g, _)) = guc_ogeleri.iter().find(|(_, oge)| oge.id() == id) {
                let secilen = *g;
                for (gg, oge) in &guc_ogeleri {
                    oge.set_checked(*gg == secilen);
                }
                ayar.guc = secilen;
                let _ = komut_tx.send(Komut::Guc(secilen));
                ayarlari_kaydet(&ayar);
            } else if let Some((ad, _)) = mic_ogeleri.iter().find(|(_, oge)| oge.id() == id) {
                let secilen = ad.clone();
                for (m, oge) in &mic_ogeleri {
                    oge.set_checked(*m == secilen);
                }
                ayar.mikrofon = Some(secilen.clone());
                let _ = komut_tx.send(Komut::Mikrofon(secilen));
                ayarlari_kaydet(&ayar);
            }
        }

        if son_mic_kontrol.elapsed() >= Duration::from_secs(3) {
            son_mic_kontrol = Instant::now();
            let yeni = cihaz::mikrofonlar();
            if yeni != mic_adlari {
                if let Ok(ogeler) = mic_menusunu_doldur(&mic_menusu, &yeni, ayar.mikrofon.as_deref()) {
                    mic_ogeleri = ogeler;
                    mic_adlari = yeni;
                }
            }
        }

        std::thread::sleep(Duration::from_millis(50));
    }

    drop(tepsi);
    Ok(())
}
