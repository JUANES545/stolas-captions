use super::*;
use crate::hold_to_type::{RecoveryHead, RecoveryKind};
use unicode_segmentation::UnicodeSegmentation;

const PREVIEW_SIZE: usize = 180;

fn review_label(
    id: &'static str,
    role: accesskit::Role,
    text: impl Into<SharedString>,
) -> impl IntoElement {
    let text = text.into();
    div().id(id).role(role).aria_label(text.clone()).child(text)
}

impl Transcript {
    pub(super) fn recovery_link(&self, cx: &mut Context<Self>) -> Option<Button> {
        let head = self.dictation.as_ref()?.source.recovery_head()?;
        Some(
            Button::new("review-dictation")
                .label(format!("Review dictation ({})", head.count))
                .track_focus(&self.review_focus)
                .on_click(cx.listener(|s, _, w, cx| {
                    if !matches!(s.page, Page::Read | Page::Settings | Page::Recovery) {
                        return;
                    }
                    let Some(d) = &mut s.dictation else { return };
                    let Some(head) = d.source.recovery_head() else {
                        return;
                    };
                    if s.page != Page::Recovery {
                        s.review_from = s.page;
                    }
                    d.review = Some(head);
                    d.preview_page = 0;
                    d.append_failed = false;
                    s.page = Page::Recovery;
                    let back = s.back_focus.clone();
                    w.on_next_frame(move |w, cx| back.focus(w, cx));
                    cx.notify();
                })),
        )
    }

    // Closing asks for a decision, not permission to display the dictation itself.
    pub(super) fn pending_exit(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.page != Page::Recovery {
            self.review_from = self.page;
        }
        if let Some(d) = &mut self.dictation {
            d.review = None;
            d.append_failed = false;
            d.preview_page = 0;
        }
        self.page = Page::Recovery;
        // The close request removed the focused Home control. Esc must already work
        // on this confirmation, without focusing a fragment or requiring a click.
        self.back_focus.focus(w, cx);
    }

    pub(super) fn recovery_view(&self, mut root: Div, cx: &mut Context<Self>) -> Div {
        let Some(d) = &self.dictation else {
            return root;
        };
        let Some(head) = d.review else {
            return root
                .child(review_label(
                    "exit-review-hint",
                    accesskit::Role::Paragraph,
                    "Pending dictation stays here until you add it to Transcript or discard it.",
                ))
                .child(div().flex().children(self.recovery_link(cx)));
        };
        let Some(words) = d.source.review_text(head.id) else {
            return root.child(review_label(
                "missing-fragment",
                accesskit::Role::Status,
                "This fragment is no longer available.",
            ));
        };
        let (kind, hint) = match head.kind {
            RecoveryKind::NotSent => (
                "Final text not sent",
                "The editor did not receive this fragment.",
            ),
            RecoveryKind::Unconfirmed => (
                "Delivery unconfirmed",
                "Some or all of this text may already be in the editor.",
            ),
            RecoveryKind::PartialDraft => (
                "Partial draft",
                "This is an unfinished draft, not final dictation. Check the editor.",
            ),
        };
        let start = d.preview_page * PREVIEW_SIZE;
        let mut glyphs = words.graphemes(true).skip(start);
        let preview: String = glyphs.by_ref().take(PREVIEW_SIZE).collect();
        let more = glyphs.next().is_some();
        let id = head.id as usize;
        let mut panel = div()
            .id(("review-fragment", id))
            .flex()
            .flex_col()
            .gap_3()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .max_w(px(760.))
            .w_full()
            .mx_auto()
            .child(div().font_weight(FontWeight::SEMIBOLD).child(review_label(
                "fragment-kind",
                accesskit::Role::Heading,
                kind,
            )))
            .child(review_label(
                "fragment-explanation",
                accesskit::Role::Paragraph,
                hint,
            ))
            .child(
                div()
                    .id("fragment-preview")
                    .role(accesskit::Role::Paragraph)
                    .aria_label(preview.clone())
                    .bg(cx.theme().muted)
                    .rounded_md()
                    .p_3()
                    .child(preview),
            );
        if d.preview_page > 0 || more {
            let page = d.preview_page;
            panel = panel.child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(review_label(
                        "excerpt-number",
                        accesskit::Role::Paragraph,
                        format!("Excerpt {}", page + 1),
                    ))
                    .child(Self::action(
                        cx,
                        "earlier-excerpt",
                        "Previous excerpt",
                        page > 0,
                        move |s, _, _| {
                            if let Some(d) = &mut s.dictation
                                && d.review.is_some_and(|r| r.id == head.id)
                            {
                                d.preview_page = page.saturating_sub(1);
                            }
                            Ok(())
                        },
                    ))
                    .child(Self::action(
                        cx,
                        "later-excerpt",
                        "Next excerpt",
                        more,
                        move |s, _, _| {
                            if let Some(d) = &mut s.dictation
                                && d.review.is_some_and(|r| r.id == head.id)
                            {
                                d.preview_page = page + 1;
                            }
                            Ok(())
                        },
                    )),
            );
        }
        let retry = d.unverified_append != Some(head.id);
        if !retry {
            panel = panel.child(review_label("recovery-error", accesskit::Role::Status, "Append not confirmed. Inspect Transcript and clear it before retrying. Fragment kept."));
        } else if d.append_failed {
            panel = panel.child(review_label(
                "recovery-error",
                accesskit::Role::Status,
                "Transcript unchanged. Fragment kept.",
            ));
        }
        panel = panel.child(
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .child(Self::action(
                    cx,
                    ("add-recovered", id),
                    if head.kind == RecoveryKind::PartialDraft {
                        "Add partial draft to Transcript"
                    } else {
                        "Add to Transcript"
                    },
                    retry,
                    move |s, w, cx| s.resolve_fragment(head, true, w, cx),
                ))
                .child(Self::action(
                    cx,
                    ("discard-recovered", id),
                    "Discard fragment",
                    true,
                    move |s, w, cx| s.resolve_fragment(head, false, w, cx),
                )),
        );
        root = root.child(panel);
        root
    }

    pub(super) fn resolve_fragment(
        &mut self,
        head: RecoveryHead,
        append: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        let Some(d) = &self.dictation else {
            return Ok(());
        };
        if self.page != Page::Recovery
            || d.review.is_none_or(|r| r.id != head.id)
            || (append && d.unverified_append == Some(head.id))
        {
            return Ok(());
        }
        let src = d.source.clone();
        let resolved = src.resolve_recovery(head.id, |words| {
            !append
                || if head.kind == RecoveryKind::PartialDraft {
                    self.append_confirmed(&format!("Partial draft: {words}"), true, false, w, cx)
                } else {
                    self.append_confirmed(words, true, true, w, cx)
                }
        });
        let d = self.dictation.as_mut().expect("review owns dictation");
        match resolved {
            Some(false) => d.append_failed = true,
            Some(true) => {
                d.review = src.recovery_head();
                d.unverified_append = None;
                d.preview_page = 0;
                d.append_failed = false;
                if d.review.is_none() {
                    self.back(w, cx);
                } else {
                    let back = self.back_focus.clone();
                    w.on_next_frame(move |w, cx| back.focus(w, cx));
                }
            }
            None => (),
        }
        Ok(())
    }
}
