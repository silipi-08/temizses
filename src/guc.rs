/// Gürültü bastırma gücü. `Otomatik` için üst sınır yoktur; Task 2 ekleyecek.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Guc {
    #[default]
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_bilinen_ve_bilinmeyen() {
        assert_eq!(Guc::parse("otomatik"), Some(Guc::Otomatik));
        assert_eq!(Guc::parse("tam"), Some(Guc::Tam));
        assert_eq!(Guc::parse("orta"), Some(Guc::Orta));
        assert_eq!(Guc::parse("hafif"), Some(Guc::Hafif));
        assert_eq!(Guc::parse("Tam"), None);
        assert_eq!(Guc::parse(""), None);
    }

    #[test]
    fn atten_db_degerleri() {
        assert_eq!(Guc::Tam.atten_db(), Some(100.0));
        assert_eq!(Guc::Orta.atten_db(), Some(30.0));
        assert_eq!(Guc::Hafif.atten_db(), Some(15.0));
        assert_eq!(Guc::Otomatik.atten_db(), None);
    }
}
