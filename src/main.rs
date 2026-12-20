#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::process::ExitCode;
use temizses::auto_guc::AutoGuc;
use temizses::denoiser::HOP;
use temizses::guc::Guc;
use temizses::Denoiser;

const KULLANIM: &str = "Kullanım: temizses --dosya <giris.wav> <cikis.wav> [--guc tam|orta|hafif|otomatik] [--rapor]
       temizses --canli [--mic <ad>] [--guc ...]   (Enter ya da stdin kapanınca çıkar; TEMIZSES_IZLE=1 istatistik yazar)
       temizses --mikrofon-dene <saniye> [--mic <ad>] [--guc ...]   (CABLE'sız yakalama + işleme denemesi)";

fn main() -> ExitCode {
    match calistir() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("Hata: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(windows)]
fn konsola_baglan() {
    use windows_sys::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

#[cfg(not(windows))]
fn konsola_baglan() {}

fn calistir() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        return temizses::tepsi::calistir();
    }
    konsola_baglan();
    let mut dosya: Option<(String, String)> = None;
    let mut guc = Guc::Tam;
    let mut rapor = false;
    let mut canli = false;
    let mut dene: Option<u64> = None;
    let mut mic: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--dosya" => {
                if i + 2 >= args.len() {
                    anyhow::bail!("--dosya için değer eksik\n{KULLANIM}");
                }
                dosya = Some((args[i + 1].clone(), args[i + 2].clone()));
                i += 3;
            }
            "--guc" => {
                if i + 1 >= args.len() {
                    anyhow::bail!("--guc için değer eksik\n{KULLANIM}");
                }
                guc = Guc::parse(&args[i + 1]).ok_or_else(|| {
                    anyhow::anyhow!("geçersiz güç '{}' (tam|orta|hafif|otomatik)\n{KULLANIM}", args[i + 1])
                })?;
                i += 2;
            }
            "--canli" => {
                canli = true;
                i += 1;
            }
            "--mikrofon-dene" => {
                if i + 1 >= args.len() {
                    anyhow::bail!("--mikrofon-dene için değer eksik\n{KULLANIM}");
                }
                dene = Some(args[i + 1].parse().map_err(|_| anyhow::anyhow!("geçersiz süre\n{KULLANIM}"))?);
                i += 2;
            }
            "--mic" => {
                if i + 1 >= args.len() {
                    anyhow::bail!("--mic için değer eksik\n{KULLANIM}");
                }
                mic = Some(args[i + 1].clone());
                i += 2;
            }
            "--rapor" => {
                rapor = true;
                i += 1;
            }
            _ => anyhow::bail!("anlaşılmayan argüman '{}'\n{KULLANIM}", args[i]),
        }
    }
    if let Some(sn) = dene {
        return temizses::ses::mikrofon_dene(mic.as_deref(), guc, std::time::Duration::from_secs(sn));
    }
    if canli {
        canli_calistir(mic, guc);
        return Ok(());
    }
    let (giris, cikis) = dosya.ok_or_else(|| anyhow::anyhow!("{KULLANIM}"))?;
    dosya_isle(&giris, &cikis, guc, rapor)
}

/// Geçici konsol girişi (Task 6 tepsiyi varsayılan yapacak): motoru çalıştırır, durumları yazar.
fn canli_calistir(mic: Option<String>, guc: Guc) {
    let (tx, rx) = temizses::ses::baslat(mic, guc, true);
    let yazici = std::thread::spawn(move || {
        for d in rx {
            eprintln!("Durum: {d:?}");
        }
    });
    let mut satir = String::new();
    let _ = std::io::stdin().read_line(&mut satir);
    let _ = tx.send(temizses::ses::Komut::Cik);
    drop(tx);
    let _ = yazici.join();
}

/// wav -> mono f32 48 kHz -> hop hop işle -> 16 bit wav (aynı uzunluk).
fn dosya_isle(giris: &str, cikis: &str, guc: Guc, rapor: bool) -> anyhow::Result<()> {
    let mut r = hound::WavReader::open(giris)?;
    let spec = r.spec();
    if spec.sample_rate != 48_000 {
        anyhow::bail!("giriş {} Hz; yalnız 48000 Hz destekleniyor", spec.sample_rate);
    }
    let ch = spec.channels as usize;
    let tum: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => r.samples::<f32>().collect::<Result<_, _>>()?,
        hound::SampleFormat::Int => {
            let olcek = (1i64 << (spec.bits_per_sample - 1)) as f32;
            r.samples::<i32>()
                .map(|s| s.map(|v| v as f32 / olcek))
                .collect::<Result<_, _>>()?
        }
    };
    let mono: Vec<f32> = tum.chunks_exact(ch).map(|f| f.iter().sum::<f32>() / ch as f32).collect();

    let mut auto = AutoGuc::new();
    let mut d = Denoiser::new(guc.atten_db().unwrap_or(30.0))?;
    let mut atten_kayit: Vec<f32> = Vec::new();
    let mut out = vec![0f32; mono.len()];
    for (g, c) in mono.chunks(HOP).zip(out.chunks_mut(HOP)) {
        let mut gi = [0f32; HOP];
        gi[..g.len()].copy_from_slice(g);
        let mut ci = [0f32; HOP];
        let lsnr = d.process_hop(&gi, &mut ci);
        if guc == Guc::Otomatik {
            let rms = (gi.iter().map(|x| x * x).sum::<f32>() / HOP as f32).sqrt();
            let rms_db = (20.0 * rms.log10()).max(-120.0);
            let atten = auto.update(lsnr, rms_db);
            d.set_atten(atten);
            atten_kayit.push(atten);
        }
        c.copy_from_slice(&ci[..c.len()]);
    }

    let mut w = hound::WavWriter::create(
        cikis,
        hound::WavSpec {
            channels: 1,
            sample_rate: 48_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        },
    )?;
    for s in out {
        w.write_sample((s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16)?;
    }
    w.finalize()?;
    if rapor && !atten_kayit.is_empty() {
        for (ad, bas, bit) in [("0-20 s", 0, 20), ("20-50 s", 20, 50), ("80-100 s", 80, 100)] {
            let dilim = &atten_kayit[(bas * 100).min(atten_kayit.len())..(bit * 100).min(atten_kayit.len())];
            if !dilim.is_empty() {
                eprintln!("rapor {ad}: ortalama atten {:.1} dB", dilim.iter().sum::<f32>() / dilim.len() as f32);
            }
        }
    }
    Ok(())
}
