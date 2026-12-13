#[derive(Default)]
pub(super) enum Transport {
    #[default]
    Idle,
    Opening,
    Open {
        observed: &'static str,
        behind: bool,
    },
    Finishing,
    Stopped,
}

impl Transport {
    pub fn ready(&mut self, dedicated: bool) {
        if matches!(self, Self::Opening) {
            *self = Self::Open {
                observed: if dedicated {
                    "Dictation input open"
                } else {
                    "Waiting for audio"
                },
                behind: false,
            };
        }
    }

    pub fn activity(&mut self, message: &'static str) {
        if let Self::Open { observed, .. } = self {
            *observed = match message {
                "Receiving playback audio..." => "Audio received",
                "Playback packets are silent or too quiet." => "Audio is silent or too quiet",
                "No playback packets from Windows." => "Waiting for audio",
                // Recognition hints do not change the last packet observation.
                _ => return,
            };
        }
    }

    pub fn backlog(&mut self, message: &str) {
        if let Self::Open { behind, .. } = self {
            *behind = !message.is_empty();
        }
    }

    pub fn label(&self, source: bool) -> &'static str {
        match self {
            Self::Idle if !source => "No source selected",
            Self::Idle => "Ready",
            Self::Opening => "Opening audio…",
            Self::Open { behind: true, .. } => "Processing buffered audio",
            Self::Open { observed, .. } => observed,
            Self::Finishing => "Finishing buffered speech…",
            Self::Stopped => "Stopped",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn empty_backlog_restores_audio_not_an_asr_or_delivery_claim() {
        let mut state = Transport::Opening;
        state.ready(false);
        assert_eq!(state.label(true), "Waiting for audio");
        state.activity("Playback packets are silent or too quiet.");
        assert_eq!(state.label(true), "Audio is silent or too quiet");
        state.backlog("Catching up. Confirmed audio is buffered; drafts may pause.");
        state.activity("Receiving playback audio...");
        assert_eq!(state.label(true), "Processing buffered audio");
        state.backlog("");
        assert_eq!(state.label(true), "Audio received");
        state = Transport::Finishing;
        state.activity("Receiving playback audio...");
        assert_eq!(state.label(true), "Finishing buffered speech…");
        state = Transport::Stopped;
        state.ready(false);
        assert_eq!(state.label(true), "Stopped");
        state = Transport::Opening;
        state.ready(true);
        assert_eq!(state.label(true), "Dictation input open");
    }
}
