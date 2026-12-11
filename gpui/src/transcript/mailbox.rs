use super::{Message, Update};
use std::{collections::VecDeque, sync::Mutex};

// Keep at most one of each replaceable update between ordered receipts.
// The soft high-water mark stops new capture, not the decoder's already admitted finals.
const HIGH_WATER: usize = 1024;
#[derive(Default)]
pub(super) struct Mailbox(Mutex<(VecDeque<Message>, usize)>);
fn replaceable(u: &Update) -> Option<u8> {
    match u {
        Update::Activity(_) => Some(0),
        Update::Backlog(_) => Some(1),
        Update::Draft(..) => Some(2),
        _ => None,
    }
}
impl Mailbox {
    pub fn publish(&self, epoch: Option<u64>, event: Update) -> bool {
        let mut state = self.0.lock().expect("transcript mailbox");
        let (q, required) = &mut *state;
        let transient = replaceable(&event);
        if let Some(kind) = transient {
            let mut replace = None;
            for (i, (e, u)) in q.iter().enumerate().rev() {
                if replaceable(u).is_none() {
                    break;
                }
                if (*e == epoch || kind != 2) && replaceable(u) == Some(kind) {
                    replace = Some(i);
                    break;
                }
            }
            if let Some(i) = replace {
                q.remove(i);
            }
        }
        q.push_back((epoch, event));
        if transient.is_none() {
            *required += 1;
        }
        *required >= HIGH_WATER
    }
    pub fn batch(&self) -> (Vec<Message>, bool) {
        let mut state = self.0.lock().expect("transcript mailbox");
        let (q, required) = &mut *state;
        let n = q.len().min(32);
        let items: Vec<_> = q.drain(..n).collect();
        *required -= items
            .iter()
            .filter(|(_, u)| replaceable(u).is_none())
            .count();
        (items, !q.is_empty())
    }
}
