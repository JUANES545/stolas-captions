use super::Source;
use anyhow::{Result, bail, ensure};
use std::{cell::Cell, collections::VecDeque, sync::Arc};

const SLOTS: usize = 8;
pub(super) const FRAGMENT_BYTES: usize = 32_768;
pub(crate) const FULL: &str =
    "Recovery full. Add or discard a fragment in Settings before dictating.";
pub(crate) const BUSY: &str =
    "Delivery slots in use. Release the shortcut and wait before dictating again.";
pub(crate) const UNCERTAIN: &str =
    "Delivery unconfirmed. Check the editor, then review the fragment in Settings.";
pub(crate) const UNSENT: &str = "Final text not sent. Review the fragment in Settings.";
pub(crate) const PARTIAL: &str =
    "Draft delivery unconfirmed. Only a partial draft is available in Settings.";
pub(crate) const DRAFT_STOPPED: &str = "Draft update stopped before writing. No final text was available; check the editor for an earlier draft.";
pub(crate) const DRAFT_WRITTEN: &str =
    "The editor received a partial draft, but dictation stopped before the final text.";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Kind {
    NotSent,
    Unconfirmed,
    PartialDraft,
}
impl Kind {
    pub(crate) fn warning(self) -> &'static str {
        match self {
            Self::NotSent => UNSENT,
            Self::Unconfirmed => UNCERTAIN,
            Self::PartialDraft => PARTIAL,
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Receipt {
    #[default]
    NotSent,
    Attempted,
    Confirmed,
}

#[derive(Default)]
pub(super) struct Recovery {
    pending: VecDeque<(u64, Kind, Arc<str>)>,
    last_id: u64,
    reserved: Vec<u64>,
    resolving: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct RecoveryHead {
    pub id: u64,
    pub count: usize,
    pub kind: Kind,
}
impl RecoveryHead {
    pub(crate) fn warning(self) -> &'static str {
        if self.count == SLOTS {
            FULL
        } else {
            self.kind.warning()
        }
    }
}

impl Recovery {
    pub(super) fn check_space(&self) -> Result<()> {
        ensure!(self.pending.len() < SLOTS, FULL);
        ensure!(self.pending.len() + self.reserved.len() < SLOTS, BUSY);
        ensure!(
            self.last_id < u64::MAX,
            "Recovery IDs exhausted. Review pending fragments and restart."
        );
        Ok(())
    }
    pub(super) fn stage(
        &mut self,
        source: &Source,
        words: String,
        provisional: bool,
    ) -> Result<Fragment> {
        ensure!(
            words.len() <= FRAGMENT_BYTES,
            "Dictation fragment too long."
        );
        ensure!(
            !words.chars().any(char::is_control),
            "Invalid dictation characters."
        );
        self.check_space()?;
        self.last_id += 1;
        self.reserved.push(self.last_id);
        Ok(Fragment {
            source: source.clone(),
            id: self.last_id,
            words,
            provisional,
            save: (!provisional).then_some(Kind::NotSent),
        })
    }
}

// Owns the recovery slot from handoff through browser buffering and receipt. Dropping a
// queued final (focus loss, disarm, receiver shutdown) preserves it without another write.
pub(super) struct Fragment {
    source: Source,
    id: u64,
    pub(super) words: String,
    provisional: bool,
    save: Option<Kind>,
}

impl Fragment {
    pub(super) fn discard(mut self) {
        self.save = None;
    }
    pub(super) fn write(
        mut self,
        space: bool,
        write: impl FnOnce(&str, &Cell<Receipt>) -> Result<()>,
    ) -> Result<()> {
        let receipt = Cell::default();
        let chunk;
        let words = if space && !self.words.is_empty() {
            chunk = format!(" {}", self.words);
            &chunk
        } else {
            &self.words
        };
        let result = write(words, &receipt);
        self.save = match (result.is_err(), receipt.get(), self.provisional) {
            (true, Receipt::NotSent, false) => Some(Kind::NotSent),
            (true, Receipt::Attempted, false) => Some(Kind::Unconfirmed),
            (true, Receipt::Attempted, true) => Some(Kind::PartialDraft),
            _ => None,
        };
        if let Some(kind) = self.save
            && !self.words.trim().is_empty()
        {
            bail!(kind.warning());
        }
        if self.provisional
            && result.is_err()
            && self.save.is_none()
            && !self.words.trim().is_empty()
        {
            bail!(if receipt.get() == Receipt::Confirmed {
                DRAFT_WRITTEN
            } else {
                DRAFT_STOPPED
            });
        }
        if result.is_ok()
            && !self.provisional
            && receipt.get() == Receipt::Confirmed
            && !self.words.trim().is_empty()
            && self.source.0.lock().unwrap().report_confirmed_delivery
        {
            self.source.note(super::DELIVERY_CONFIRMED.into());
        }
        result
    }
}

impl Drop for Fragment {
    fn drop(&mut self) {
        let mut s = self.source.0.lock().unwrap();
        let r = &mut s.recovery;
        r.reserved.retain(|&id| id != self.id);
        if let Some(kind) = self.save
            && !self.words.trim().is_empty()
        {
            let at = r.pending.partition_point(|(id, _, _)| *id < self.id);
            r.pending
                .insert(at, (self.id, kind, self.words.trim().into()));
        }
        let wake = !r.pending.is_empty();
        let notify = s.notify.clone();
        drop(s);
        if wake && let Some(n) = notify {
            n();
        }
    }
}

impl Source {
    pub(crate) fn review_text(&self, id: u64) -> Option<Arc<str>> {
        let s = self.0.lock().unwrap();
        let (head, _, words) = s.recovery.pending.front()?;
        (*head == id
            && s.recovery
                .reserved
                .first()
                .is_none_or(|earlier| *earlier >= id))
        .then(|| words.clone())
    }

    // This shared module also builds inside the separate GPUI fixture crate.
    #[cfg(feature = "fixtures")]
    pub(crate) fn fixture_unsent(&self, words: &str) -> Result<()> {
        let fragment = self
            .0
            .lock()
            .unwrap()
            .recovery
            .stage(self, words.into(), false)?;
        drop(fragment);
        Ok(())
    }
    #[cfg(any(test, feature = "fixtures"))]
    pub(super) fn stage(&self, words: &str, provisional: bool) -> Result<Fragment> {
        self.0
            .lock()
            .unwrap()
            .recovery
            .stage(self, words.into(), provisional)
    }

    pub(crate) fn recovery_head(&self) -> Option<RecoveryHead> {
        let s = self.0.lock().unwrap();
        let &(id, kind, _) = s.recovery.pending.front()?;
        // A later failure must not overtake an earlier final awaiting its receipt.
        if s.recovery
            .reserved
            .first()
            .is_some_and(|earlier| *earlier < id)
        {
            return None;
        }
        Some(RecoveryHead {
            id,
            kind,
            count: s.recovery.pending.len(),
        })
    }

    pub(crate) fn resolve_recovery(
        &self,
        id: u64,
        resolve: impl FnOnce(&str) -> bool,
    ) -> Option<bool> {
        let words = {
            let mut s = self.0.lock().unwrap();
            let (head, _, words) = s.recovery.pending.front()?;
            if *head != id
                || s.recovery.resolving
                || s.recovery
                    .reserved
                    .first()
                    .is_some_and(|earlier| *earlier < id)
            {
                return None;
            }
            let words = words.clone();
            s.recovery.resolving = true;
            words
        };
        let resolved = resolve(&words);
        let mut s = self.0.lock().unwrap();
        if resolved {
            s.recovery.pending.pop_front();
        }
        s.recovery.resolving = false;
        Some(resolved)
    }
    #[cfg(test)]
    pub(crate) fn fixture_partial_draft(&self) {
        self.stage("draft", true)
            .unwrap()
            .write(false, |_, receipt| {
                receipt.set(Receipt::Attempted);
                bail!("No draft receipt")
            })
            .unwrap_err();
    }
    #[cfg(any(test, feature = "fixtures"))]
    pub(crate) fn fixture_uncertain(&self, words: &str) {
        self.stage(words, false)
            .unwrap()
            .write(false, |_, receipt| {
                receipt.set(Receipt::Attempted);
                bail!("Synthetic write without receipt")
            })
            .unwrap_err();
    }

    #[cfg(feature = "fixtures")]
    pub(crate) fn fixture_review_draft(&self, words: &str) {
        self.stage(words, true)
            .unwrap()
            .write(false, |_, receipt| {
                receipt.set(Receipt::Attempted);
                bail!("No draft receipt")
            })
            .unwrap_err();
    }
}
