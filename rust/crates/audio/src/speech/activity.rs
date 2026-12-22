use super::{Result, SpeechError, native::Session};
use crate::SAMPLE_RATE as RATE;
use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) struct Region {
    pub first: usize,
    pub end: usize,
    pub speaker: Option<i32>,
    pub continues: bool,
}

impl Region {
    pub fn new(first: usize, end: usize) -> Self {
        Self {
            first,
            end,
            speaker: None,
            continues: false,
        }
    }
}

#[derive(Debug, Copy, Clone, serde::Serialize, serde::Deserialize)]
struct Turn {
    first: usize,
    end: usize,
    speaker: i32,
}

fn overlap(left: Turn, right: Turn) -> usize {
    left.end
        .min(right.end)
        .saturating_sub(left.first.max(right.first))
}

// Keep the original order of native slots for tied durations.
fn accumulate(items: &mut Vec<(i32, usize)>, speaker: i32, duration: usize) {
    if let Some((_, sum)) = items.iter_mut().find(|(id, _)| *id == speaker) {
        *sum += duration;
    } else {
        items.push((speaker, duration));
    }
}

fn partition(voice: &[Region], turns: &[Turn]) -> Vec<Region> {
    let mut output = Vec::new();
    for &region in voice {
        let mut candidates: Vec<_> = turns
            .iter()
            .copied()
            .filter(|t| t.end > region.first && t.first < region.end)
            .collect();
        if candidates.is_empty() {
            output.push(region);
            continue;
        }
        let mut covered = Vec::new();
        for t in &candidates {
            accumulate(
                &mut covered,
                t.speaker,
                t.end.min(region.end) - t.first.max(region.first),
            );
        }
        candidates.sort_by_key(|t| t.first);
        let mut previous = candidates[0];
        let mut cursor = region.first;
        for turn in candidates.into_iter().skip(1) {
            let middle = (previous.end + turn.first).div_ceil(2);
            if turn.speaker == previous.speaker {
                if turn.end > previous.end {
                    previous = turn;
                }
            } else if previous.end <= turn.first + 2400
                && middle > cursor + 5600
                && region.end > middle + 5600
            {
                output.push(Region {
                    first: cursor,
                    end: middle,
                    speaker: Some(previous.speaker),
                    continues: false,
                });
                cursor = middle;
                previous = turn;
            }
        }
        if cursor == region.first {
            let mut best = covered
                .iter()
                .find(|(id, _)| *id == previous.speaker)
                .copied()
                .unwrap();
            for pair in covered {
                if pair.1 > best.1 {
                    best = pair;
                }
            }
            output.push(Region {
                speaker: Some(best.0),
                ..region
            });
        } else {
            output.push(Region {
                first: cursor,
                speaker: Some(previous.speaker),
                ..region
            });
        }
    }
    output
}

// Match native slot IDs only when the two subwindows share actual speech.
fn join(left: &mut Vec<Turn>, right: Vec<Turn>, boundary: usize, context: usize) {
    let mut pairs: Vec<(i32, i32, usize)> = Vec::new();
    for &a in left.iter().filter(|t| t.end > boundary - context) {
        for &b in &right {
            let n = overlap(a, b);
            if n == 0 {
                continue;
            }
            if let Some(pair) = pairs
                .iter_mut()
                .find(|p| p.0 == a.speaker && p.1 == b.speaker)
            {
                pair.2 += n;
            } else {
                pairs.push((a.speaker, b.speaker, n));
            }
        }
    }
    pairs.sort_by_key(|p| std::cmp::Reverse(p.2));
    let mut mapping = Vec::new();
    for (old, new, n) in pairs {
        if n >= 1600 && !mapping.iter().any(|&(a, b)| a == old || b == new) {
            mapping.push((old, new));
        }
    }
    let mut next = left.iter().map(|t| t.speaker + 1).max().unwrap_or(1).max(1);
    left.retain(|t| t.first < boundary);
    for turn in left.iter_mut() {
        turn.end = turn.end.min(boundary);
    }
    for mut t in right {
        let id = mapping
            .iter()
            .find(|(_, b)| *b == t.speaker)
            .map(|p| p.0)
            .unwrap_or_else(|| {
                mapping.push((next, t.speaker));
                next += 1;
                next - 1
            });
        if t.end > boundary {
            t.first = t.first.max(boundary);
            t.speaker = id;
            left.push(t);
        }
    }
}

pub(super) trait Diarizer {
    fn accelerated(&self) -> bool;
    fn turns(&mut self, samples: &[f32]) -> Result<Vec<(Range<usize>, i32)>>;
}

impl Diarizer for Session<'_> {
    fn accelerated(&self) -> bool {
        self.device().gpu
    }

    fn turns(&mut self, samples: &[f32]) -> Result<Vec<(Range<usize>, i32)>> {
        Session::turns(self, samples)
    }
}

fn run_turns(session: &mut impl Diarizer, samples: &[f32], offset: usize) -> Result<Vec<Turn>> {
    match session.turns(samples) {
        Ok(turns) => Ok(turns
            .into_iter()
            .map(|(range, speaker)| Turn {
                first: range.start + offset,
                end: range.end + offset,
                speaker,
            })
            .collect()),
        Err(SpeechError::Native(17)) => {
            if samples.len() <= RATE * 4 {
                return Ok(vec![]);
            }
            let middle = samples.len() / 2;
            let context = RATE.min(samples.len() / 8);
            let mut left = run_turns(session, &samples[..middle + context], offset)?;
            let right = run_turns(
                session,
                &samples[middle - context..],
                offset + middle - context,
            )?;
            join(&mut left, right, offset + middle, context);
            Ok(left)
        }
        Err(e) => Err(e),
    }
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Speakers {
    previous: Vec<Turn>,
    boundary: usize,
}

impl Speakers {
    fn continuation(&self, turns: &[Turn], regions: &mut [Region]) {
        let Some(last) = self
            .previous
            .iter()
            .filter(|t| t.first < self.boundary)
            .min_by_key(|t| std::cmp::Reverse(t.end))
        else {
            return;
        };
        let mut evidence = Vec::new();
        let clipped = |t: &Turn| Turn {
            end: t.end.min(self.boundary),
            ..*t
        };
        for &turn in turns {
            let shared = self
                .previous
                .iter()
                .filter(|t| t.speaker == last.speaker)
                .map(|before| overlap(turn, clipped(before)))
                .sum();
            accumulate(&mut evidence, turn.speaker, shared);
        }
        evidence.sort_by_key(|pair| std::cmp::Reverse(pair.1));
        let Some(&(id, best)) = evidence.first() else {
            return;
        };
        if best < 1600 || evidence.get(1).is_some_and(|p| best <= p.1 * 2) {
            return;
        }
        let other: usize = turns
            .iter()
            .filter(|t| t.speaker == id)
            .map(|&turn| {
                self.previous
                    .iter()
                    .filter(|t| t.speaker != last.speaker)
                    .map(|before| overlap(turn, clipped(before)))
                    .sum::<usize>()
            })
            .sum();
        if let Some(first) = regions.iter_mut().find(|r| r.end > self.boundary) {
            first.continues = first.speaker == Some(id)
                && best > other * 2
                && first.first <= last.end.min(self.boundary) + RATE * 3 / 2;
        }
    }

    pub fn separate<D: Diarizer>(
        &mut self,
        slot: &mut Option<D>,
        samples: &[f32],
        offset: usize,
        voice: &[Region],
        boundary: usize,
        cpu: impl FnOnce() -> Result<D>,
    ) -> Result<Vec<Region>> {
        if voice.is_empty() {
            self.previous.clear();
            return Ok(vec![]);
        }
        let first = (voice[0].first - offset).saturating_sub(RATE / 2);
        let end = samples
            .len()
            .min(voice.last().unwrap().end - offset + RATE / 2);
        let run = |detector: &mut D| run_turns(detector, &samples[first..end], offset + first);
        let session = slot.as_mut().ok_or(SpeechError::Unavailable)?;
        let native = match run(session) {
            Err(_) if session.accelerated() => {
                // Release the failing allocator before loading another copy.
                // Neither the preceding speaker state nor the PCM has changed.
                *slot = None;
                run(slot.insert(cpu()?))?
            }
            other => other?,
        };
        let mut regions = partition(voice, &native);
        let mut turns = Vec::new();
        for t in native {
            for r in voice {
                let first = t.first.max(r.first);
                let end = t.end.min(r.end);
                if first < end {
                    turns.push(Turn { first, end, ..t });
                }
            }
        }
        if offset < self.boundary && boundary > self.boundary {
            self.continuation(&turns, &mut regions);
        }
        self.previous = turns;
        self.boundary = boundary;
        Ok(regions)
    }
}

pub(super) fn detect(
    session: Option<&mut Session<'_>>,
    samples: &[f32],
    offset: usize,
) -> Result<Vec<Region>> {
    if samples.iter().all(|&x| x == 0.0) {
        return Ok(vec![]);
    }
    match session {
        None => Ok(vec![Region::new(offset, offset + samples.len())]),
        Some(vad) => Ok(vad
            .voice(samples)?
            .into_iter()
            .map(|r: Range<usize>| Region::new(offset + r.start, offset + r.end))
            .collect()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, rc::Rc};

    struct Probe {
        gpu: bool,
        fail: bool,
        calls: Rc<RefCell<Vec<(bool, usize, usize)>>>,
    }

    impl Diarizer for Probe {
        fn accelerated(&self) -> bool {
            self.gpu
        }

        fn turns(&mut self, pcm: &[f32]) -> Result<Vec<(Range<usize>, i32)>> {
            self.calls
                .borrow_mut()
                .push((self.gpu, pcm.as_ptr() as usize, pcm.len()));
            if self.fail {
                Err(SpeechError::Native(if self.gpu { 9 } else { 23 }))
            } else {
                Ok(vec![(1600..pcm.len() - 1600, 2)])
            }
        }
    }

    #[test]
    fn speaker_gpu_failure_reuses_the_pcm_and_keeps_cpu_across_overlapping_windows() {
        let calls = Rc::new(RefCell::new(Vec::new()));
        let probe = |gpu| Probe {
            gpu,
            fail: gpu,
            calls: calls.clone(),
        };
        let mut slot = Some(probe(true));
        let mut prior = Speakers::default();
        let samples = vec![0.1; RATE];
        let voice = [Region::new(RATE * 2, RATE * 3)];
        let boundary = RATE * 3;
        let first = prior
            .separate(&mut slot, &samples, RATE * 2, &voice, boundary, || {
                Ok(probe(false))
            })
            .unwrap();
        assert_eq!(
            first,
            [Region {
                speaker: Some(2),
                ..voice[0]
            }]
        );
        let next_voice = [Region::new(boundary - RATE / 2, boundary + RATE / 2)];
        // Checkpoint sent to a replacement worker must preserve turn continuity.
        let mut restored: Speakers =
            serde_json::from_slice(&serde_json::to_vec(&prior).unwrap()).unwrap();
        let next = restored
            .separate(
                &mut slot,
                &samples,
                boundary - RATE / 2,
                &next_voice,
                boundary + RATE / 2,
                || panic!("CPU lane should stay resident"),
            )
            .unwrap();
        assert_eq!(
            next,
            [Region {
                speaker: Some(2),
                continues: true,
                ..next_voice[0]
            }]
        );
        let source = samples.as_ptr() as usize;
        assert_eq!(
            &*calls.borrow(),
            &[
                (true, source, RATE),
                (false, source, RATE),
                (false, source, RATE)
            ]
        );
    }

    #[test]
    fn speaker_cpu_failure_is_reported_without_committing_the_bad_window() {
        let calls = Rc::new(RefCell::new(Vec::new()));
        let probe = |gpu| Probe {
            gpu,
            fail: true,
            calls: calls.clone(),
        };
        let mut slot = Some(probe(true));
        let mut prior = Speakers {
            boundary: RATE,
            ..Default::default()
        };
        let result = prior.separate(
            &mut slot,
            &vec![0.1; RATE],
            RATE,
            &[Region::new(RATE, 2 * RATE)],
            2 * RATE,
            || Ok(probe(false)),
        );
        assert!(matches!(result, Err(SpeechError::Native(23))));
        assert_eq!(calls.borrow().len(), 2);
        assert_eq!(prior.boundary, RATE);
    }

    #[test]
    fn short_interruptions_do_not_split_the_dominant_speaker() {
        let region = Region::new(0, 32000);
        let turns = [
            Turn {
                first: 0,
                end: 12000,
                speaker: 1,
            },
            Turn {
                first: 10000,
                end: 32000,
                speaker: 2,
            },
        ];
        let regions = partition(&[region], &turns);
        assert_eq!(regions[0].end, 11000);
        assert_eq!(regions[1].speaker, Some(2));
        let short = [
            Turn {
                first: 0,
                end: 1000,
                speaker: 1,
            },
            turns[1],
        ];
        let regions = partition(&[region], &short);
        assert_eq!(
            regions,
            [Region {
                speaker: Some(2),
                ..region
            }]
        );
    }
}
