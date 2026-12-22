use resona_audio::{Kind, SAMPLE_RATE as S, speech::*};

#[test]
fn sparse_gigaam_windows_preserve_analysis_frame_and_trailing_margin() {
    let mut samples = vec![0.0; S * 2];
    assert!(gigaam_window(&samples, 0..samples.len()).is_none());
    samples[1440] = 1.0;
    samples[24000] = -1.0;
    assert_eq!(
        gigaam_window(&samples, 100..samples.len()),
        Some(1040..28001)
    );
    assert_eq!(gigaam_window(&samples, 1440..24001), Some(1440..24001));
    assert_eq!(gigaam_window(&samples, 1441..24000), None);
}

#[test]
fn truncated_window_uses_only_complete_retries_with_correct_offsets() {
    #[derive(Default)]
    struct Mock(usize);
    impl Decoder for Mock {
        fn run(&mut self, pcm: &[f32]) -> Result<Prediction> {
            self.0 += 1;
            if self.0 == 1 {
                return Err(SpeechError::Truncated);
            }
            assert_eq!(pcm.len(), 3 * S);
            Ok(Prediction {
                text: " phrase ".into(),
                tokens: vec![-1..22, 100..200, 190..3100],
                ..Default::default()
            })
        }
    }
    let mut decoder = Mock::default();
    let spans = decode_window(&mut decoder, &vec![1; 6 * S], true).unwrap();
    assert_eq!(
        spans,
        [
            Span {
                start: 100,
                end: 3000,
                text: "phrase".into()
            },
            Span {
                start: 3100,
                end: 6000,
                text: "phrase".into()
            },
        ]
    );
}

#[test]
fn cuda_failure_replays_once_per_backend_and_remembers_cpu_until_job_ends() {
    let mut backend = Backend::gigaam4(Kind::Meeting, true, true, None);
    let mut calls = vec![];
    for _ in 0..2 {
        backend
            .retry(|lane| {
                calls.push(lane);
                if lane == Backend::Cpu {
                    Ok(())
                } else {
                    Err(SpeechError::ProcessLost)
                }
            })
            .unwrap();
    }
    assert_eq!(
        calls,
        [Backend::Cuda, Backend::Vulkan, Backend::Cpu, Backend::Cpu]
    );
    assert_eq!(
        Backend::gigaam4(Kind::Dictation, true, true, None),
        Backend::Cpu
    );
    assert_eq!(
        Backend::gigaam4(Kind::Meeting, false, true, None),
        Backend::Auto
    );
}
