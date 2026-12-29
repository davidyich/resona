//! A resident CPU helper, shared by consecutive windows in a dictation worker.
//! Only the model path, language and bounded audio cross its anonymous pipes.
use super::{Pipe, command, receive, send};
use crate::speech::{Decoder, Prediction, Result, Span, SpeechError};
use std::{
    io::{Read, Write},
    path::Path,
    process::Stdio,
};

pub struct TinyAsr(Pipe);

impl TinyAsr {
    pub fn load(path: &Path, language: &str) -> Result<Self> {
        let exe = std::env::current_exe()?
            .with_file_name(format!("resona-tinyasr{}", std::env::consts::EXE_SUFFIX));
        let child = command(&exe)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let mut pipe = Pipe::open(child)?;
        send(
            pipe.input.as_mut().ok_or(SpeechError::ProcessLost)?,
            &(path, language),
        )?;
        let mut reply = [0; 6];
        pipe.output
            .read_exact(&mut reply)
            .map_err(|_| SpeechError::Unavailable)?;
        if &reply != b"ready\n" {
            return Err(SpeechError::Unavailable);
        }
        Ok(Self(pipe))
    }
}

impl Decoder for TinyAsr {
    fn run(&mut self, samples: &[f32]) -> Result<Prediction> {
        if samples.is_empty() || samples.len() > crate::SAMPLE_RATE * 60 {
            return Err(SpeechError::Window);
        }
        // Both supported platforms use little-endian floats.
        let bytes = bytemuck::cast_slice::<f32, u8>(samples);
        let input = self.0.input.as_mut().ok_or(SpeechError::ProcessLost)?;
        input
            .write_all(&(bytes.len() as u32).to_le_bytes())
            .and_then(|_| input.write_all(bytes))
            .and_then(|_| input.flush())
            .map_err(|_| SpeechError::ProcessLost)?;
        let parts: Vec<(i64, i64, String)> = receive(&mut self.0.output)?;
        let limit = samples.len().div_ceil(crate::PER_MS) as i64;
        let mut prediction = Prediction::default();
        for (start, end, text) in parts {
            let end = end.min(limit);
            if start >= 0 && start < end && !text.trim().is_empty() {
                prediction.segments.push(Span { start, end, text });
            }
        }
        Ok(prediction)
    }
}
