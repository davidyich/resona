use crate::{Channel, Result, Track, decode};
use std::ops::Range;

type Loader = Box<dyn FnMut(&str) -> Result<Vec<u8>> + Send>;

// Track order matters when saturating. Keep the original index while sorting
// by time to skip nonintersecting FLACs even on a seek far into a long meeting.
struct Span {
    order: usize,
    track: Track,
    bounds: Range<usize>,
    prefix_end: usize,
}

pub(super) struct Source {
    spans: Vec<Span>,
    active: Vec<usize>,
    cache: Vec<(usize, Vec<i16>)>,
    load: Loader,
    end: usize,
}

impl Source {
    pub fn release(&mut self) {
        self.cache.clear();
    }

    pub fn new(tracks: Vec<Track>, end: usize, load: Loader) -> Result<Self> {
        let mut spans = Vec::with_capacity(tracks.len());
        for (order, track) in tracks.into_iter().enumerate() {
            spans.push(Span {
                order,
                bounds: track.range()?,
                track,
                prefix_end: 0,
            });
        }
        spans.sort_by_key(|s| s.bounds.start);
        let mut last = 0;
        for span in &mut spans {
            last = last.max(span.bounds.end);
            span.prefix_end = last;
        }
        Ok(Self {
            spans,
            active: Vec::new(),
            cache: Vec::with_capacity(4),
            load,
            end,
        })
    }

    pub fn read(
        &mut self,
        channel: Option<Channel>,
        start: usize,
        samples: &mut [i16],
    ) -> Result<()> {
        samples.fill(0);
        let end = (start + samples.len()).min(self.end);
        if start >= end {
            return Ok(());
        }
        let first = self.spans.partition_point(|s| s.prefix_end <= start);
        self.active.clear();
        for (index, span) in self.spans.iter().enumerate().skip(first) {
            if span.bounds.start >= end {
                break;
            }
            if span.bounds.end > start && channel.is_none_or(|c| span.track.channel == c) {
                self.active.push(index);
            }
        }
        self.active.sort_unstable_by_key(|&i| self.spans[i].order);
        for &index in &self.active {
            let span = &self.spans[index];
            // Two adjacent chunks per channel cover both sides of a seam.
            if let Some(hit) = self.cache.iter().position(|(id, _)| *id == index) {
                self.cache[hit..].rotate_left(1);
            } else {
                let bytes = (self.load)(&span.track.name)?;
                let pcm = decode(&bytes, span.track.samples)?;
                if self.cache.len() == 4 {
                    self.cache.remove(0);
                }
                self.cache.push((index, pcm));
            }
            let pcm = &self.cache.last().unwrap().1;
            let left = span.bounds.start.max(start);
            let right = span.bounds.end.min(end);
            let dest = &mut samples[left - start..right - start];
            for (sum, &sample) in dest.iter_mut().zip(&pcm[left - span.bounds.start..]) {
                *sum = sum.saturating_add(sample);
            }
        }
        Ok(())
    }
}
