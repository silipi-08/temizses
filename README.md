# TemizSes

GPU gerektirmeyen, **DeepFilterNet3** tabanlı gerçek zamanlı Windows mikrofon gürültü temizleyici (Rust).

- **Sıfır GPU / VRAM:** Tamamen CPU üzerinde çalışır (~%2–3 CPU, ~90 MB RAM `audiodg.exe` içinde).
- **Düşük gecikme:** Equalizer APO VST2 eklentisi olarak doğrudan mikrofonun üstüne oturur; sanal kablo tamponu yoktur (~35–40 ms toplam: 30 ms DFN3 + ~5–10 ms WASAPI).
- **Otomatik güç:** Ortam gürültüsü tabanına göre bastırma şiddetini kendisi ayarlar (`Otomatik`), istenirse sabit moda alınabilir (`Hafif`, `Orta`, `Tam`, `Kapali`).

## Hızlı Kurulum (Equalizer APO — önerilen)

1. **Equalizer APO (1.4.2+)** indirip kurun (resmi SourceForge sayfasından).
2. `DeviceSelector.exe` penceresinde **Capture devices** sekmesine geçin ve **yalnızca kendi mikrofonunuzu** işaretleyip onaylayın (Playback sekmesine dokunmayın).
3. [Releases](https://github.com/silipi-08/temizses/releases/latest) sayfasından `temizses-v0.3.0-windows-x64.zip` paketini indirin.
4. Zip içindeki `temizses.dll` dosyasını `C:\Program Files\EqualizerAPO\VSTPlugins\` klasörüne kopyalayın.
5. `C:\Program Files\EqualizerAPO\config\config.txt` dosyasına şu satırları ekleyin (`config.example.txt` şablon olarak pakette bulunur):

```text
Stage: capture
Device: <mikrofon-adin-veya-GUID>
VSTPlugin: Library temizses.dll
```

> **İpucu:** Equalizer APO, `Device:` alanında aygıt adını `"<Aygıt Adı> <Bağlantı Adı>"` sırasıyla ya da doğrudan aygıtın GUID'iyle (`{xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx}`) eşleştirir. Hoparlör/kulaklık çıkışlarını etkilememek için `Stage: capture` satırını mutlaka bırakın.

6. Discord, oyun, OBS vb. uygulamalarda giriş aygıtı olarak doğrudan **kendi mikrofonunuzu** seçin. Ayrı bir uygulama açık tutmanız gerekmez; Windows her açıldığında otomatik çalışır.

7. **Discord kullanıyorsanız bu adımı atlamayın:** Ayarlar › Ses ve Görüntü › Gelişmiş Ses Ayarları bölümünde **Sistem Ses Girişi İşlemesini Atla** seçeneğini **kapatın**.

> **Neden?** Bu seçenek açıkken Discord mikrofonu Windows'un ses işlemesini atlayarak açar; Equalizer APO ve dolayısıyla TemizSes hiç devreye girmez, üstelik hiçbir hata da görünmez. TemizSes Discord'da işe yaramıyor gibiyse önce buraya bakın. Sesin iki kez temizlenmemesi için Discord'un kendi **Gürültü Engelleme** ayarını da "Yok" yapmanız önerilir.

## `Guc` Parametresi

`config.txt` dosyasını kaydedince değişiklik yeniden başlatma olmadan anında uygulanır:

| Ayar | `config.txt` satırı | Açıklama |
|---|---|---|
| **Otomatik** (varsayılan) | `VSTPlugin: Library temizses.dll` | Gürültü tabanına göre otomatik ayar (30 dB–100 dB) |
| **Tam** | `VSTPlugin: Library temizses.dll "Guc" 1` | Maksimum bastırma (100 dB) |
| **Orta** | `VSTPlugin: Library temizses.dll "Guc" 0.5` | Dengeli bastırma (30 dB) |
| **Hafif** | `VSTPlugin: Library temizses.dll "Guc" 0.25` | Hafif bastırma (15 dB) |
| **Kapalı** (bypass) | `VSTPlugin: Library temizses.dll "Guc" 0` | İşlemesiz ham mikrofon (veya satır başına `#` koyun) |

## Örnek Hız ve Gereksinimler

- Windows 10/11 (x64)
- **48 kHz** mikrofon örnekleme hızı (farklı hızlarda VST2 eklentisi sesi işlemeden geçirir)
- Büyük Windows güncellemeleri APO kaydını sıfırlarsa `DeviceSelector.exe`'yi açıp mikrofon kutusunu yeniden işaretlemeniz yeterlidir.

## CLI / Dosya Modu

Paket içindeki `temizses.exe` ile çevrimdışı 48 kHz WAV dosyaları temizlenebilir:

```powershell
temizses.exe --dosya giris.wav cikis.wav --guc tam
```

Desteklenen güç değerleri: `tam`, `orta`, `hafif`, `otomatik`. İsteğe bağlı `--rapor` bayrağı `otomatik` modda ayrıntı yazar.

*(Eski sanal kablo modu `--canli` ile kaynak kodda durur; düşük gecikme için yukarıdaki Equalizer APO VST2 kurulumu önerilir.)*

## Tepsi Simgesi

`temizses.exe` argümansız açılınca sistem tepsisinde bir mikrofon simgesi gösterir. Ses işlemez; `config.txt` içindeki `temizses.dll` satırını yönetir:

- **Seçilecek mikrofon:** Discord gibi uygulamalarda seçmeniz gereken cihazın Windows'taki tam adı (`Device:` satırı GUID ile yazılmışsa görünür).
- **Açık:** satırı etkinleştirir ya da başına `#` koyar. Simge açıkken vurgu renginin açık tonunda, kapalıyken gri ve üstü çizilidir.
- **Güç:** Otomatik / Tam / Orta / Hafif.
- **Windows ile başlat:** simgeyi oturum açılışına ekler.
- **Güncellemeleri denetle (günde bir):** simge açıkken günde bir kez GitHub'da yeni sürüm arar. Varsa simgede turuncu nokta belirir ve menüdeki satır indirme sayfasını açar. Kendiliğinden hiçbir şey indirmez ya da kurmaz; GitHub'a sıradan bir web isteğinden başka veri gitmez. İşareti kaldırınca istek yapılmaz.
- **Simgeyi kapat:** yalnız simge kapanır, gürültü bastırma sürer.

## Kaynaktan Derleme

1. [Rust](https://www.rust-lang.org/) (1.70+) kurun.
2. [Rikorose/DeepFilterNet](https://github.com/Rikorose/DeepFilterNet) deposunu indirin.
3. `Cargo.toml` içindeki `deep_filter` bağımlılığının `path` değerini kendi bilgisayarınızdaki `DeepFilterNet/libDF` yoluna göre güncelleyin.
4. Derleme ve test:

```powershell
cargo test
cargo build --release
```

Çıktılar `target\release\temizses.dll` (VST2 eklentisi) ve `target\release\temizses.exe` (CLI / tepsi uygulaması) olarak üretilir.

## Lisans ve Atıf

- TemizSes: [MIT](LICENSE)
- Gürültü bastırma modeli: [DeepFilterNet](https://github.com/Rikorose/DeepFilterNet) (MIT / Apache-2.0)
