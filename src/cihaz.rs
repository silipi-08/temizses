//! Ses cihazı adları ve seçimi. Saf işlevler test edilebilir; `mikrofonlar` cpal'a sorar.

use crate::ses::Durum;
use cpal::traits::{DeviceTrait, HostTrait};

/// Girdi olarak seçilirse çift işleme ya da döngü yaratacak cihaz mı?
/// ("Mikrofon (NVIDIA Broadcast)" zaten işlenmiş ses; "CABLE Output" bizim kendi çıkışımız.)
pub fn dongu_cihazi_mi(ad: &str) -> bool {
    ad.contains("NVIDIA Broadcast") || ad.contains("CABLE")
}

/// Çıkış cihazı adları arasından VB-Cable girişini ("CABLE Input") seçer.
pub fn cable_sec(adlar: &[String]) -> Result<usize, Durum> {
    adlar.iter().position(|a| a.contains("CABLE Input")).ok_or(Durum::CableYok)
}

/// Giriş cihazları arasından kullanılacak mikrofonun sırası ve "varsayılan izleniyor mu".
/// Sıra: ayardaki (döngü değilse ve takılıysa) -> sistem varsayılanı (döngü değilse) ->
/// döngü olmayanlardan mikrofon dizisi, sonra adında mikrofon geçen, sonra ilki.
/// Windows varsayılanı hiçbir zaman değiştirilmez.
pub fn mikrofon_adi_sec(girisler: &[String], varsayilan: Option<&str>, ayar: Option<&str>) -> Option<(usize, bool)> {
    let bul = |ad: &str| girisler.iter().position(|g| g == ad);
    if let Some(i) = ayar.filter(|a| !dongu_cihazi_mi(a)).and_then(bul) {
        return Some((i, false));
    }
    if let Some(i) = varsayilan.filter(|a| !dongu_cihazi_mi(a)).and_then(bul) {
        return Some((i, true));
    }
    let oncelik = |ad: &str| {
        let k = ad.to_lowercase();
        if k.contains("dizisi") || k.contains("array") {
            0
        } else if k.contains("mikrofon") || k.contains("microphone") {
            1
        } else {
            2
        }
    };
    girisler
        .iter()
        .enumerate()
        .filter(|(_, a)| !dongu_cihazi_mi(a))
        .min_by_key(|(i, a)| (oncelik(a), *i))
        .map(|(i, _)| (i, true))
}

/// Varsayılan mikrofona düşülmüşken, ayardaki (döngü olmayan) mikrofon geri takıldı mı?
pub fn secili_geri_geldi_mi(girisler: &[String], ayar: Option<&str>, varsayilan_izleniyor: bool) -> bool {
    if !varsayilan_izleniyor {
        return false;
    }
    let Some(ad) = ayar.filter(|a| !dongu_cihazi_mi(a)) else {
        return false;
    };
    girisler.iter().any(|g| g == ad)
}

/// Seçilebilir mikrofonlar: giriş cihazları, döngü cihazları hariç.
pub fn mikrofonlar() -> Vec<String> {
    let host = cpal::default_host();
    let Ok(cihazlar) = host.input_devices() else {
        return Vec::new();
    };
    cihazlar
        .filter_map(|d| d.name().ok())
        .filter(|a| !dongu_cihazi_mi(a))
        .collect()
}
