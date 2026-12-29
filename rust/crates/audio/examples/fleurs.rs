//! Compare complete 16 kHz mono s16le clips, one session per model/language.
//! Usage: fleurs MODEL_DIR SPEECH_BUNDLE PCM_DIR MODEL_ID LANGUAGE
use resona_audio::{
    Kind, pcm_from_le,
    speech::{
        Backend, Decoder, ModelId, ModelStore, TinyAsr,
        native::{Role, Runtime},
        samples_from_pcm,
    },
};
use serde_json::json;
use std::{env, fs, path::Path, sync::atomic::AtomicBool, time::Instant};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args().skip(1).collect();
    let [models, bundle, clips, model, language] = args.as_slice() else {
        return Err("Expected MODEL_DIR SPEECH_BUNDLE PCM_DIR MODEL_ID LANGUAGE".into());
    };
    let id: ModelId = model.parse()?;
    let path = ModelStore::new(models)
        .verified(id, &AtomicBool::new(false))?
        .ok_or("Missing or corrupt model")?;
    let runtime;
    let mut decoder: Box<dyn Decoder> = if id == ModelId::Tinyasr {
        Box::new(TinyAsr::load(&path, language)?)
    } else {
        runtime = Runtime::verified_for(Path::new(bundle), Kind::Dictation, Backend::Cpu)?;
        let mut session = runtime.load(&path, Role::Speech, Backend::Cpu, Some(4))?;
        if id != ModelId::Gigaam {
            session.language(language)?;
        }
        Box::new(session)
    };
    let mut files = fs::read_dir(clips)?
        .map(|e| e.map(|e| e.path()))
        .collect::<Result<Vec<_>, _>>()?;
    files.retain(|p| p.extension().is_some_and(|ext| ext == "pcm"));
    files.sort();
    if files.is_empty() {
        return Err("No PCM samples".into());
    }
    for file in files {
        let samples = samples_from_pcm(&pcm_from_le(&fs::read(&file)?)?);
        let start = Instant::now();
        let prediction = decoder.run(&samples)?;
        let ms = start.elapsed().as_secs_f64() * 1000.;
        let parts: Vec<_> = prediction
            .segments
            .iter()
            .filter(|s| s.start >= 0 && s.end > s.start && !s.text.trim().is_empty())
            .map(|s| s.text.trim())
            .collect();
        let text = if parts.is_empty() {
            prediction.text
        } else {
            parts.join(" ")
        };
        println!(
            "{}",
            json!({"file":file.file_stem().and_then(|s| s.to_str()), "samples":samples.len(),
            "text":text, "ms":ms})
        );
    }
    Ok(())
}
