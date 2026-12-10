use super::{FRAME, SECOND};
use std::collections::VecDeque;

const CAP: usize = 64_000; // Two seconds of mono s16le at 16 kHz.
const FRAME_BYTES: usize = 320; // 10 ms

#[derive(Default)]
pub(super) struct History {
    pcm: VecDeque<u8>,
    end: u64,
    floor: u64,
}
impl History {
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.pcm.len()
    }
    pub fn expire(&mut self, now: u64) {
        let cut = self.floor.max(now.saturating_sub(2 * SECOND));
        self.floor = self.floor.max(cut);
        let start = self.end.saturating_sub(self.pcm.len() as u64 / 2 * FRAME);
        if cut <= start || self.pcm.is_empty() {
            return;
        }
        let n = (cut.saturating_sub(start).div_ceil(FRAME) as usize)
            .saturating_mul(2)
            .min(self.pcm.len());
        for sample in self.pcm.iter_mut().take(n) {
            *sample = 0;
        }
        self.pcm.drain(..n);
    }
    pub fn reset(&mut self, cut: u64) {
        let (left, right) = self.pcm.as_mut_slices();
        left.fill(0);
        right.fill(0);
        self.pcm.clear();
        self.floor = self.floor.max(cut);
        self.end = 0;
    }
    pub fn packet(&mut self, stamp: u64, bytes: &[u8]) {
        if bytes.is_empty() || bytes.len() % 2 != 0 || stamp == 0 {
            self.reset(self.end);
            return;
        }
        let end = stamp + (bytes.len() / 2) as u64 * FRAME;
        if self.end != 0 && stamp.abs_diff(self.end) > FRAME {
            self.reset(self.end); // Never join across a missing, repeated or out-of-order interval.
        }
        let skip = self.floor.saturating_sub(stamp).div_ceil(FRAME) as usize;
        if skip >= bytes.len() / 2 {
            return;
        }
        let bytes = &bytes[(skip * 2).max(bytes.len().saturating_sub(CAP))..];
        if self.pcm.capacity() == 0 {
            self.pcm.reserve_exact(CAP);
        }
        self.pcm
            .drain(..self.pcm.len().saturating_sub(CAP - bytes.len()));
        self.pcm.extend(bytes);
        self.end = end;
    }
    pub fn take(&mut self, press: u64) -> Option<(u64, Vec<u8>)> {
        self.expire(press);
        let end = self.end;
        let start = end.saturating_sub(self.pcm.len() as u64 / 2 * FRAME);
        let before = (press.saturating_sub(start) / FRAME) as usize * 2;
        let pcm = self.pcm.make_contiguous();
        let before = before.min(pcm.len());
        let mut prefix = None;
        if press >= start && press.saturating_sub(end) <= SECOND / 20 && before >= 2 {
            let mut onset = None;
            let mut quiet = 0;
            for (i, frame) in pcm[..before].chunks(FRAME_BYTES).enumerate() {
                if crate::audio::has_signal(frame) {
                    onset.get_or_insert(i * FRAME_BYTES);
                    quiet = 0;
                } else {
                    quiet += frame.len();
                    if quiet >= 6400 {
                        onset = None;
                    } // A 200 ms pause separates phrases.
                }
            }
            if let Some(i) = onset
                && quiet <= 1600
            {
                prefix = Some((start + i as u64 / 2 * FRAME, pcm[i..].to_vec()));
            }
        }
        // A packet may straddle key-down while the destination is being verified.
        let after = (press.saturating_sub(start).div_ceil(FRAME) as usize).saturating_mul(2);
        if prefix.is_none() && after < pcm.len() && end > press {
            prefix = Some((start + after as u64 / 2 * FRAME, pcm[after..].to_vec()));
        }
        self.reset(press.max(end));
        prefix
    }
}
