use crate::audio::{SECOND, has_signal};

struct Boundary {
    end: usize,
    prefix: String,
    matches: u8,
}

/// Draft-only cursor. Boundaries are PCM byte offsets in the current passage,
/// not estimated offsets derived from token counts or speaking speed.
#[derive(Default)]
pub struct Preview {
    start: usize,
    prefix: String,
    candidate: Option<Boundary>,
    last: String,
    last_end: usize,
}

impl Preview {
    pub fn window(&self, pcm: &[u8]) -> Option<(usize, usize, bool)> {
        let length = pcm.len() - self.start;
        // Without a safe seam, refresh the whole remaining span less often
        // rather than inventing a prefix or freezing until the final pass.
        if length > 9 * SECOND && pcm.len().saturating_sub(self.last_end) < 2 * SECOND {
            return None;
        }
        let end = pcm.len();
        if length > 4 * SECOND && self.candidate.is_none() {
            let lo = end.saturating_sub(SECOND / 3).max(self.start);
            if let Some(cut) = (lo..end)
                .step_by(320)
                .rev()
                .find(|&i| i > SECOND / 5 && !has_signal(&pcm[i - SECOND / 5..i]))
            {
                return Some((self.start, cut, true));
            }
        }
        Some((self.start, end, false))
    }

    pub fn update(&mut self, tail: &str, end: usize, boundary: bool) -> Option<String> {
        self.last_end = end;
        let combined = if self.prefix.is_empty() {
            tail.to_owned()
        } else if tail.is_empty() {
            self.prefix.clone()
        } else {
            format!("{} {}", self.prefix, tail)
        };
        if let Some(b) = self.candidate.as_mut() {
            let suffix = combined
                .strip_prefix(&b.prefix)
                .and_then(|s| s.strip_prefix(' '));
            if suffix.is_some_and(|s| !s.trim().is_empty()) {
                b.matches += 1;
                if b.matches >= 2 {
                    let b = self.candidate.take().unwrap();
                    // Replay only the last 100 ms of the verified 200 ms silence,
                    // not any of the speech represented by the agreed prefix.
                    self.start = b.end - SECOND / 10;
                    self.prefix = b.prefix;
                }
            } else if combined != b.prefix {
                self.candidate = None;
            }
        } else if boundary && !tail.trim().is_empty() {
            self.candidate = Some(Boundary {
                end,
                prefix: combined.clone(),
                matches: 0,
            });
        }
        if combined == self.last {
            None
        } else {
            self.last.clone_from(&combined);
            Some(combined)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn advance_only_after_two_matching_revisions_and_replay_only_silence() {
        let mut p = Preview::default();
        let mut pcm = vec![42; 5 * SECOND];
        pcm[4 * SECOND..].fill(0);
        let (_, cut, found) = p.window(&pcm).unwrap();
        assert!(found);
        p.update("muy, muy bien", cut, true);
        p.update("muy, muy bien por", pcm.len(), false);
        assert_eq!(p.start, 0);
        p.update("muy, muy bien por ejemplo", pcm.len(), false);
        assert_eq!(p.start, cut - SECOND / 10);
        assert!(!has_signal(&pcm[p.start..cut]));
        assert_eq!(
            p.update("por ejemplo hoy", pcm.len(), false).as_deref(),
            Some("muy, muy bien por ejemplo hoy")
        );
    }
    #[test]
    fn corrected_boundary_is_not_frozen() {
        let mut p = Preview::default();
        p.update("la caja", 5 * SECOND, true);
        p.update("la casa roja", 6 * SECOND, false);
        assert!(p.candidate.is_none());
        assert_eq!(p.start, 0);
    }
}
