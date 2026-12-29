//! Handy FLEURS measurements, imported by scripts/update-speech-catalog.py.
//! CPU is the common reference tier, independent of any hardware on this machine.
use super::{CATALOG, Kind, LazyLock, ModelId};
use serde::Deserialize;
use std::collections::HashMap;

#[derive(Deserialize)]
struct Catalog {
    models: HashMap<ModelId, Reference>,
}

#[derive(Deserialize)]
struct Reference {
    sha256: String,
    seconds_per_30s: f64,
    streaming: bool,
    errors: HashMap<String, f64>,
}

static HANDY: LazyLock<Catalog> = LazyLock::new(|| {
    serde_json::from_str(include_str!("handy.json")).expect("validated speech catalog")
});

impl ModelId {
    fn reference(self) -> Option<&'static Reference> {
        let entry = HANDY.models.get(&self)?;
        (self.spec()?.sha256 == entry.sha256).then_some(entry)
    }

    /// Seconds per 30 s on a reference Ryzen 4750U and error percentage.
    pub fn handy_measurement(self, language: &str) -> Option<(f64, f64)> {
        let stats = self.reference()?;
        Some((stats.seconds_per_30s, *stats.errors.get(language)?))
    }
}

// T3 Code v0.1.18, packages/shared/src/speech.ts and speechRecommendationPolicy.json.
// Prefer a usable model within 5 s, then within 10 s, then the fastest.
// If no measured candidate clears 20% for every language, keep Resona's fallback.
fn score(stats: &Reference, languages: &str) -> Option<(u8, f64)> {
    let mut sum = 0.;
    let mut worst = 0_f64;
    let mut count = 0;
    for code in languages.split(',') {
        let error = *stats.errors.get(code)?;
        if error >= 20. {
            return None;
        }
        sum += error.ln();
        worst = worst.max(error);
        count += 1;
    }
    let mean = (sum / f64::from(count)).exp();
    let wait = stats.seconds_per_30s;
    if wait > 10. {
        return Some((2, wait + mean / 1000.));
    }
    let blended = (mean + worst) * 0.5 * if stats.streaming { 0.95 } else { 1. };
    let cost = (blended + 3.).ln() + 1.25_f64.log(3.) * wait.max(1.5).ln();
    Some((u8::from(wait > 5.), cost))
}

pub(super) fn recommended(languages: &str) -> Option<ModelId> {
    CATALOG
        .iter()
        .map(|spec| spec.id)
        .filter(|id| id.supports(Kind::Dictation) && id.supports_language(languages))
        .filter_map(|id| Some((id, score(id.reference()?, languages)?)))
        .min_by(|(_, a), (_, b)| a.0.cmp(&b.0).then_with(|| a.1.total_cmp(&b.1)))
        .map(|(id, _)| id)
}

#[test]
fn measurements_require_the_exact_artifact_and_all_languages() {
    for (&id, entry) in &HANDY.models {
        assert!(id.reference().is_some(), "{id:?}");
        for code in entry.errors.keys() {
            assert!(id.supports_language(code), "{id:?} {code}");
        }
    }
    assert!(ModelId::WhisperTurbo.handy_measurement("es").is_none());
    assert_eq!(recommended("zh,ru"), None);
    assert_eq!(recommended("es,pt"), Some(ModelId::CohereNano));
    assert_eq!(recommended("pt,es"), recommended("es,pt"));
    assert_eq!(recommended("uk,en"), Some(ModelId::Parakeet));
}
