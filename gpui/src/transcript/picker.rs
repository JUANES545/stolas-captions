use super::*;
use gpui_kit::component::{WindowExt, dialog::DialogEntrance};

impl Transcript {
    pub(super) fn open_picker(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.page != Page::Read || self.receiver.is_some() || w.has_active_dialog(cx) {
            return;
        }
        self.source_focus.focus(w, cx);
        self.page = Page::Sources;
        self.picker_page = 0;
        self.refresh_picker();
        let owner = cx.weak_entity();
        w.open_dialog(cx, move |dialog, _, _| {
            let finish = owner.clone();
            let body = owner.clone();
            dialog
                .title("Choose audio source")
                .w(px(840.))
                .centered()
                .entrance(DialogEntrance::None)
                .overlay_closable(false)
                .on_close(move |_, w, cx| {
                    let _ = finish.update(cx, |s, cx| s.finish_picker(w, cx));
                })
                .content(move |content, w, cx| {
                    let view = body.update(cx, |s, cx| s.picker_body(w, cx)).ok();
                    content.children(view)
                })
        });
        let weak = cx.weak_entity();
        let clock = cx.background_executor().clone();
        self.picker_timer = Some(w.spawn(cx, async move |cx| {
            loop {
                clock.timer(std::time::Duration::from_millis(450)).await;
                let keep = cx
                    .update(|w, cx| {
                        weak.update(cx, |s, cx| {
                            if s.page != Page::Sources || !w.has_active_dialog(cx) {
                                return false;
                            }
                            if crate::appearance_settings::hwnd(w).is_ok_and(|h| unsafe {
                                windows_sys::Win32::UI::WindowsAndMessaging::IsIconic(h) != 0
                            }) {
                                s.release_previews();
                            } else {
                                w.refresh();
                            }
                            true
                        })
                    })
                    .ok()
                    .and_then(Result::ok)
                    .unwrap_or(false);
                if !keep {
                    break;
                }
            }
        }));
        cx.notify();
    }

    fn release_previews(&mut self) {
        for slot in self.thumbnails.drain(..) {
            *slot.borrow_mut() = Default::default();
        }
    }

    fn refresh_picker(&mut self) {
        self.check_source();
        self.release_previews();
        self.picker_epoch += 1;
        self.picker_error = None;
        match targets::list() {
            Ok(items) => self.choices = items,
            Err(_) => {
                self.choices.clear();
                self.picker_error = Some("Could not list windows. Try Refresh.".into());
            }
        }
    }

    pub(super) fn finish_picker(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.check_source();
        self.release_previews();
        self.choices.clear();
        self.picker_epoch += 1;
        self.picker_timer.take();
        if self.page == Page::Sources {
            self.page = Page::Read;
        }
        let focus = if self.receiver.is_some() && !self.stopping {
            self.stop_focus.clone()
        } else if self.receiver.is_some() {
            self.nav_focus.clone()
        } else {
            self.source_focus.clone()
        };
        w.on_next_frame(move |w, cx| focus.focus(w, cx));
        cx.notify();
    }

    fn choose(&mut self, source: AudioSource, epoch: u64, w: &mut Window, cx: &mut Context<Self>) {
        if self.page != Page::Sources
            || self.receiver.is_some()
            || self.picker_epoch != epoch
            || !w.has_active_dialog(cx)
        {
            return;
        }
        if source.open_window().is_err() || !source.window_present() {
            self.refresh_picker();
            self.picker_error = Some("Window closed. Choose another source.".into());
        } else if crate::preferences::save_source(&source).is_err() {
            self.picker_error = Some("Could not save this audio source.".into());
        } else {
            self.source = Some(source);
            if let Some(d) = &self.dictation {
                d.source.select(self.source.clone());
            }
            self.status.clear();
            self.transport = Transport::Idle;
            w.close_dialog(cx);
            self.finish_picker(w, cx);
            self.arm_for_source();
        }
        w.refresh();
        cx.notify();
    }

    fn picker_body(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let width = f32::from(w.viewport_size().width);
        let height = f32::from(w.viewport_size().height);
        let cols = if width >= 850. {
            3
        } else if width >= 540. {
            2
        } else {
            1
        };
        let rows = if height >= 545. { 2 } else { 1 };
        let count = cols * rows;
        let pages = self.choices.len().div_ceil(count).max(1);
        self.picker_page = self.picker_page.min(pages - 1);
        let epoch = self.picker_epoch;
        let active = self.receiver.is_some();
        let mut bar = div()
            .flex()
            .gap_2()
            .items_center()
            .child(
                div()
                    .flex_1()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Windows"),
            )
            .child(
                Button::new("refresh-windows")
                    .label("Refresh")
                    .accessibility_label("Refresh windows")
                    .on_click(cx.listener(|s, _, w, cx| {
                        if s.page != Page::Sources {
                            return;
                        }
                        s.refresh_picker();
                        w.refresh();
                        cx.notify();
                    })),
            );
        if pages > 1 {
            for (id, label, forward) in [("previous", "Previous", false), ("next", "Next", true)] {
                if forward {
                    bar = bar.child(format!("{} / {pages}", self.picker_page + 1));
                }
                bar = bar.child(
                    Button::new(id)
                        .label(if forward { "›" } else { "‹" })
                        .accessibility_label(label)
                        .disabled(if forward {
                            self.picker_page + 1 == pages
                        } else {
                            self.picker_page == 0
                        })
                        .on_click(cx.listener(move |s, _, w, cx| {
                            if s.page != Page::Sources || s.picker_epoch != epoch {
                                return;
                            }
                            s.release_previews();
                            s.picker_epoch += 1;
                            s.picker_page = if forward {
                                (s.picker_page + 1).min(pages - 1)
                            } else {
                                s.picker_page.saturating_sub(1)
                            };
                            w.refresh();
                            cx.notify();
                        })),
                );
            }
        }
        let mut view = div().flex().flex_col().gap_2().child(bar);
        if let Some(error) = &self.picker_error {
            view = view.child(gpui_kit::component::live_region::LiveRegion::new(
                "source-picker-error",
                error.clone(),
            ));
        }
        if active {
            let label = self.transport.label(true);
            view = view.child(
                div()
                    .id("picker-capture")
                    .role(accesskit::Role::Status)
                    .aria_label(label)
                    .child(label),
            );
        }
        if self.choices.is_empty() {
            view = view.child(
                div()
                    .id("empty-picker")
                    .role(accesskit::Role::Status)
                    .aria_label("No windows available.")
                    .child("No windows available."),
            );
        }
        let preview_h = ((height - 245.) / rows as f32 - 36.).clamp(54., 128.);
        self.thumbnails.resize_with(count, Default::default);
        let start = self.picker_page * count;
        for (r, chunk) in self
            .choices
            .iter()
            .skip(start)
            .take(count)
            .cloned()
            .collect::<Vec<_>>()
            .chunks(cols)
            .enumerate()
        {
            let mut row = div().w_full().flex().gap_2();
            for (c, target) in chunk.iter().cloned().enumerate() {
                let selected =
                    matches!(&self.source,Some(AudioSource::Window(t)) if t.same_window(&target));
                let id = target.hwnd() as usize;
                let mut title = target.title().to_string();
                if self
                    .choices
                    .iter()
                    .filter(|t| t.title() == target.title())
                    .count()
                    > 1
                {
                    title = format!("{} · {title}", start + r * cols + c + 1);
                }
                let slot = self.thumbnails[r * cols + c].clone();
                let available = slot.borrow().available();
                let name = target.to_string();
                let surface = div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .child(
                        div()
                            .relative()
                            .flex()
                            .items_center()
                            .justify_center()
                            .w_full()
                            .h(px(preview_h))
                            .bg(cx.theme().background)
                            .children((!available).then_some("Preview unavailable"))
                            .child(crate::previews::card(target.clone(), slot)),
                    )
                    .child(div().w_full().min_w_0().truncate().child(if selected {
                        format!("✓ {title}")
                    } else {
                        title
                    }));
                row = row.child(
                    Button::new(("window-card", id))
                        .flex_1()
                        .min_w_0()
                        .h(px(preview_h + 34.))
                        .p_1()
                        .accessibility_label(name)
                        .when(selected, |b| b.tooltip("Current audio source"))
                        .child(surface)
                        .disabled(active)
                        .on_click(cx.listener(move |s, _, w, cx| {
                            s.choose(AudioSource::Window(target.clone()), epoch, w, cx)
                        })),
                );
            }
            for _ in chunk.len()..cols {
                row = row.child(div().flex_1());
            }
            view = view.child(row);
        }
        let pc = matches!(self.source, Some(AudioSource::EntirePc));
        view = view.child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_2()
                .mt_2()
                .child(
                    Button::new("pc-source")
                        .label(if pc {
                            "✓ Entire PC audio"
                        } else {
                            "Entire PC audio"
                        })
                        .accessibility_label("Entire PC audio")
                        .tooltip(if pc {
                            "Current audio source. All apps, including notifications."
                        } else {
                            "All apps, including notifications."
                        })
                        .disabled(active)
                        .on_click(cx.listener(move |s, _, w, cx| {
                            s.choose(AudioSource::EntirePc, epoch, w, cx)
                        })),
                )
                .child(
                    div()
                        .id("pc-scope")
                        .role(accesskit::Role::Paragraph)
                        .aria_label("All apps, including notifications.")
                        .child("All apps, including notifications."),
                ),
        );
        #[cfg(feature = "fixtures")]
        if self.fixture && std::env::var("STOLAS_FIXTURE_VIEW").as_deref() == Ok("source-race") {
            view = view
                .child(
                    Button::new("race-start")
                        .label("Start synthetic dictation")
                        .on_click(cx.listener(|s, _, w, cx| {
                            s.start_mode(true, w, cx);
                            w.refresh();
                        })),
                )
                .child(
                    Button::new("race-stale")
                        .label("Dispatch stale selection")
                        .on_click(cx.listener(move |s, _, w, cx| {
                            s.choose(AudioSource::EntirePc, epoch, w, cx)
                        })),
                );
        }
        view
    }
}
