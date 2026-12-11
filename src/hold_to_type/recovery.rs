use super::Source;
use anyhow::{Result, bail, ensure};
use std::{cell::Cell, collections::VecDeque, sync::Arc};

const SLOTS: usize = 8;
pub(super) const FRAGMENT_BYTES: usize = 32_768;
pub(crate) const FULL: &str =
    "Recovery full. Add or discard a fragment in Settings before dictating.";
pub(crate) const UNCERTAIN: &str =
    "Delivery unconfirmed. Check the editor, then review the fragment in Settings.";

#[derive(Default)]
pub(super) struct Recovery {
    pending: VecDeque<(u64, Arc<str>)>,
    last_id: u64,
    reserved: usize,
    resolving: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct RecoveryHead {
    pub id: u64,
    pub count: usize,
}
impl RecoveryHead {
    pub(crate) fn warning(self) -> &'static str {
        if self.count == SLOTS { FULL } else { UNCERTAIN }
    }
}

impl Recovery {
    pub(super) fn check_space(&self) -> Result<()> {
        ensure!(self.pending.len() + self.reserved < SLOTS, FULL);
        ensure!(
            self.last_id < u64::MAX,
            "Recovery IDs exhausted. Restart after reviewing pending fragments."
        );
        Ok(())
    }
}

impl Source {
    // Reserve before touching the destination, never while waiting for its receipt.
    pub(super) fn checked_write(
        &self,
        words: &str,
        write: impl FnOnce(&Cell<bool>) -> Result<()>,
    ) -> Result<()> {
        let words = words.trim();
        ensure!(
            words.len() <= FRAGMENT_BYTES,
            "Dictation fragment too long. Nothing sent."
        );
        let id = {
            let mut s = self.0.lock().unwrap();
            s.recovery.check_space()?;
            s.recovery.reserved += 1;
            s.recovery.last_id += 1;
            s.recovery.last_id
        };
        let awaiting_receipt = Cell::new(false);
        let result = write(&awaiting_receipt);
        let mut s = self.0.lock().unwrap();
        s.recovery.reserved -= 1;
        if result.is_err() && awaiting_receipt.get() && !words.is_empty() {
            s.recovery.pending.push_back((id, words.into()));
            let full = s.recovery.pending.len() == SLOTS;
            if let Some(notify) = s.notify.clone() {
                drop(s);
                notify();
            }
            bail!(if full { FULL } else { UNCERTAIN });
        }
        result
    }

    pub(crate) fn recovery_head(&self) -> Option<RecoveryHead> {
        let s = self.0.lock().unwrap();
        Some(RecoveryHead {
            id: s.recovery.pending.front()?.0,
            count: s.recovery.pending.len(),
        })
    }

    // The local edit control can send synchronous notifications. Never hold a mutex across append.
    pub(crate) fn resolve_recovery(
        &self,
        id: u64,
        resolve: impl FnOnce(&str) -> bool,
    ) -> Option<bool> {
        let words = {
            let mut s = self.0.lock().unwrap();
            let (head, words) = s.recovery.pending.front()?;
            if *head != id || s.recovery.resolving {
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
    pub(crate) fn fixture_uncertain(&self, words: &str) {
        self.checked_write(words, |attempt| {
            attempt.set(true);
            bail!("Synthetic write without receipt")
        })
        .unwrap_err();
    }
}
