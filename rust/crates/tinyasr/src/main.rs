// SPDX-License-Identifier: GPL-3.0-or-later
//! Standalone CPU transcriber. The first line is [model_path, language]:
//! one code, a pair of comma-separated codes, or "auto" for the full model.
//! After the ready line, accept a little-endian u32 byte count and mono 16 kHz
//! f32 PCM per request. Return one JSON line of [start_ms, end_ms, text] triples.
use flate2::bufread::GzDecoder;
use std::{
    fs::File,
    io::{self, BufRead, BufReader, Read, Write},
    path::PathBuf,
};
use tinyasr::{DEFAULT_BEAM, Files, Models, SAMPLE_RATE, Transcription, lid};

fn member(input: &mut impl BufRead, limit: u64) -> io::Result<Vec<u8>> {
    let mut data = Vec::new();
    GzDecoder::new(input)
        .take(limit + 1)
        .read_to_end(&mut data)?;
    if data.len() as u64 > limit {
        return Err(io::Error::other("Oversized model"));
    }
    Ok(data)
}

fn load(path: PathBuf, auto: bool) -> io::Result<(Models, Option<lid::Model>)> {
    // Consecutive gzip members in catalog order. Only auto mode needs TinyLID.
    let mut input = BufReader::new(File::open(path)?);
    let asr = member(&mut input, 48 << 20)?;
    let vad = member(&mut input, 4 << 20)?;
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get().min(4));
    let mut models = Models::load(Files {
        asr: &asr,
        vad: &vad,
    })
    .map_err(io::Error::other)?;
    models.set_threads(threads);
    drop(asr);
    let detector = if auto {
        let mut detector =
            lid::Model::from_bytes(&member(&mut input, 8 << 20)?).map_err(io::Error::other)?;
        detector.set_vad(&vad).map_err(io::Error::other)?;
        detector.set_threads(threads);
        Some(detector)
    } else {
        None
    };
    Ok((models, detector))
}

fn languages<'a>(setting: &'a str, supported: Vec<&'a str>) -> io::Result<Vec<&'a str>> {
    if setting == "auto" {
        return Ok(supported);
    }
    let codes: Vec<_> = setting.split(',').collect();
    if codes.len() > 2
        || codes.iter().any(|code| !supported.contains(code))
        || (codes.len() == 2 && codes[0] == codes[1])
    {
        return Err(io::Error::other("Unsupported language selection"));
    }
    Ok(codes)
}

fn detect<'a>(detector: &'a lid::Model, pcm: &[f32], allowed: &[&str]) -> Option<&'a str> {
    let speech = detector.speech(pcm)?;
    if speech.is_empty() {
        return None;
    }
    let scores = detector.predict_parallel(&speech, lid::Mode::Fast);
    let scores = detector.restrict(&scores, allowed);
    best_allowed(detector.languages(), &scores, allowed)
}

// TinyLID also scores "other". Never pass it or an excluded code to the ASR.
fn best_allowed<'a>(names: &'a [String], scores: &[f32], allowed: &[&str]) -> Option<&'a str> {
    names
        .iter()
        .zip(scores)
        .filter(|(code, _)| allowed.contains(&code.as_str()))
        .max_by(|a, b| a.1.total_cmp(b.1))
        .map(|(code, _)| code.as_str())
}

fn main() -> io::Result<()> {
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    let mut config = String::new();
    (&mut input).take(65536).read_line(&mut config)?;
    let (path, language): (PathBuf, String) = serde_json::from_str(&config)?;
    let (models, detector) = load(path, language == "auto" || language.contains(','))?;
    let allowed = languages(&language, models.langs())?;
    writeln!(output, "ready")?;
    output.flush()?;
    while !input.fill_buf()?.is_empty() {
        let mut size = [0; 4];
        input.read_exact(&mut size)?;
        let size = u32::from_le_bytes(size);
        if size == 0 || size > 60 * SAMPLE_RATE * 4 || size % 4 != 0 {
            return Err(io::Error::other("Invalid PCM window"));
        }
        let mut data = vec![0; size as usize];
        input.read_exact(&mut data)?;
        let pcm: Vec<_> = data
            .chunks_exact(4)
            .map(|s| f32::from_le_bytes(s.try_into().unwrap()))
            .collect();
        let mut segments = Vec::new();
        let code = match &detector {
            Some(detector) => detect(detector, &pcm, &allowed),
            None => allowed.first().copied(),
        };
        let transcription = code
            .into_iter()
            .flat_map(|code| Transcription::new(&models, &pcm, &[code], DEFAULT_BEAM));
        for words in transcription {
            let (Some(first), Some(last)) = (words.first(), words.last()) else {
                continue;
            };
            let start = (first.start * 1000.).round() as i64;
            let end = (last.end * 1000.).round() as i64;
            let mut text = String::new();
            for word in words {
                if !text.is_empty() && !word.join {
                    text.push(' ');
                }
                text.push_str(&word.text);
            }
            segments.push((start, end, text));
        }
        serde_json::to_writer(&mut output, &segments)?;
        writeln!(output)?;
        output.flush()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn excluded_language_cannot_win_even_when_ranked_first() -> io::Result<()> {
        let names = ["uk", "ru", "en", "other"].map(String::from);
        for (setting, expected) in [
            ("ru,en", "ru"),
            ("en,uk", "uk"),
            ("ru,uk", "uk"),
            ("auto", "uk"),
            ("en", "en"),
        ] {
            let allowed = languages(setting, vec!["en", "ru", "uk"])?;
            assert_eq!(
                best_allowed(&names, &[0.4, 0.09, 0.01, 0.5], &allowed),
                Some(expected)
            );
        }
        for invalid in ["", "ru,", "ru,ru", "ru,fr", "auto,en", "en,uk,ru"] {
            assert!(languages(invalid, vec!["en", "ru", "uk"]).is_err());
        }
        Ok(())
    }
}
