use crate::audio::{SECOND, has_signal};

struct Boundary {
    end: usize,
    prefix: String,
    agreement: Option<String>,
}

// A decode ending in silence may add a period that disappears when more
// speech arrives. Compare at the same PCM cut, never across arbitrary text.
// Only the tentative last word's terminal punctuation may change.
fn agrees_at_cut<'a>(candidate: &str, revision: &'a str) -> Option<(&'a str, bool)> {
    let (before, word) = candidate.rsplit_once(' ').unwrap_or(("", candidate));
    let remaining = if before.is_empty() {
        revision
    } else {
        revision.strip_prefix(before)?.strip_prefix(' ')?
    };
    let (next, suffix) = remaining.split_once(' ').unwrap_or((remaining, ""));
    let trim = |c: char| matches!(c, '.' | ',' | ';' | ':' | '?' | '!' | '…');
    let stem = word.trim_end_matches(trim);
    if stem.is_empty() || stem != next.trim_end_matches(trim) {
        return None;
    }
    let end = revision.len() - remaining.len() + next.len();
    Some((&revision[..end], !suffix.trim().is_empty()))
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
        let advancing = end > self.last_end;
        self.last_end = end;
        let combined = if self.prefix.is_empty() {
            tail.to_owned()
        } else if tail.is_empty() {
            self.prefix.clone()
        } else {
            format!("{} {}", self.prefix, tail)
        };
        if let Some(b) = self.candidate.as_mut() {
            if let Some((prefix, extended)) = agrees_at_cut(&b.prefix, &combined) {
                if !extended {
                    b.agreement = None;
                } else if advancing && b.agreement.as_deref() == Some(prefix) {
                    let b = self.candidate.take().unwrap();
                    // Replay only the last 100 ms of the verified 200 ms silence,
                    // not any of the speech represented by the agreed prefix.
                    self.start = b.end - SECOND / 10;
                    self.prefix = prefix.to_owned();
                } else if advancing {
                    b.agreement = Some(prefix.to_owned());
                }
            } else {
                self.candidate = None;
            }
        } else if boundary && !tail.trim().is_empty() {
            self.candidate = Some(Boundary {
                end,
                prefix: combined.clone(),
                agreement: None,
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
        p.update("muy, muy bien por ejemplo", pcm.len() + 320, false);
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

    #[test]
    fn terminal_punctuation_can_change_but_a_replayed_revision_is_not_evidence() {
        let mut p = Preview::default();
        p.update("Sí, sí.", 5 * SECOND, true);
        p.update("Sí, sí,", 5 * SECOND + 320, false);
        assert!(p.candidate.as_ref().is_some_and(|b| b.agreement.is_none()));
        p.update("Sí, sí, por", 6 * SECOND, false);
        p.update("Sí, sí, por ejemplo", 6 * SECOND, false);
        assert_eq!(p.start, 0);
        p.update("Sí, sí, por ejemplo hoy", 7 * SECOND, false);
        assert_eq!(p.prefix, "Sí, sí,");
        assert_eq!(
            p.update("por ejemplo mañana", 8 * SECOND, false).as_deref(),
            Some("Sí, sí, por ejemplo mañana")
        );
        assert!(agrees_at_cut("go go.", "go now please").is_none());
        assert!(agrees_at_cut("we can.", "we cannot stop").is_none());
    }
}
