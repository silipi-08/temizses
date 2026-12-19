use std::process::ExitCode;
use temizses::denoiser::HOP;
use temizses::guc::Guc;
use temizses::Denoiser;

const KULLANIM: &str = "Kullanım: temizses --dosya <giris.wav> <cikis.wav> [--guc tam|orta|hafif|otomatik]";

fn main() -> ExitCode {
    match calistir() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("Hata: {e}");
            ExitCode::FAILURE
        }
    }
}

fn calistir() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut dosya: Option<(String, String)> = None;
    let mut guc = Guc::Tam;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--dosya" if i + 2 < args.len() => {
                dosya = Some((args[i + 1].clone(), args[i + 2].clone()));
                i += 3;
            }
            "--guc" if i + 1 < args.len() => {
                guc = Guc::parse(&args[i + 1]).ok_or_else(|| {
                    anyhow::anyhow!("geçersiz güç '{}' (tam|orta|hafif)\n{KULLANIM}", args[i + 1])
                })?;
                i += 2;
            }
            _ => anyhow::bail!("anlaşılmayan argüman '{}'\n{KULLANIM}", args[i]),
        }
    }
    let (giris, cikis) = dosya.ok_or_else(|| anyhow::anyhow!("{KULLANIM}"))?;
    let db = guc
        .atten_db()
        .ok_or_else(|| anyhow::anyhow!("otomatik henüz yok"))?;
    dosya_isle(&giris, &cikis, db)
}

/// wav -> mono f32 48 kHz -> hop hop işle -> 16 bit wav (aynı uzunluk).
fn dosya_isle(giris: &str, cikis: &str, atten_db: f32) -> anyhow::Result<()> {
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

    let mut d = Denoiser::new(atten_db)?;
    let mut out = vec![0f32; mono.len()];
    for (g, c) in mono.chunks(HOP).zip(out.chunks_mut(HOP)) {
        let mut gi = [0f32; HOP];
        gi[..g.len()].copy_from_slice(g);
        let mut ci = [0f32; HOP];
        d.process_hop(&gi, &mut ci);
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
    Ok(())
}
