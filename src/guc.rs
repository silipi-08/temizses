/// Gürültü bastırma gücü. `Otomatik` için üst sınır yoktur; Task 2 ekleyecek.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Guc {
    Otomatik,
    Tam,
    Orta,
    Hafif,
}

impl Guc {
    /// DeepFilterNet attenuation limit (dB). `Otomatik` sabit bir değer taşımaz.
    pub fn atten_db(self) -> Option<f32> {
        match self {
            Guc::Tam => Some(100.0),
            Guc::Orta => Some(30.0),
            Guc::Hafif => Some(15.0),
            Guc::Otomatik => None,
        }
    }

    pub fn parse(s: &str) -> Option<Guc> {
        match s {
            "otomatik" => Some(Guc::Otomatik),
            "tam" => Some(Guc::Tam),
            "orta" => Some(Guc::Orta),
            "hafif" => Some(Guc::Hafif),
            _ => None,
        }
    }
}
