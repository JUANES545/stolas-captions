use gpui_kit::component::{ActiveTheme, button::Button, switch::Switch};
use gpui_kit::*;
use std::{cell::Cell, rc::Rc};

const TITLE: &str = "Stolas Captions - GPUI pilot";
const FRAGMENTS: [&str; 2] = ["El tren llegó.", "Next stop: Central."];

enum Event {
    Draft(&'static str),
    Final(&'static str),
    Done,
}

struct Pilot {
    paragraphs: Vec<&'static str>,
    draft: Option<&'static str>,
    preview: bool,
    copied: Option<&'static str>,
    session: Option<Task<()>>,
    epoch: u64,
    fixture: bool,
    painted: Rc<Cell<bool>>,
}

impl Pilot {
    fn stop(&mut self, cx: &mut Context<Self>) {
        self.epoch += 1;
        self.session.take();
        self.draft = None;
        cx.notify();
    }

    fn replay(&mut self, cx: &mut Context<Self>) {
        self.stop(cx);
        self.paragraphs.clear();
        self.copied = None;
        self.painted.set(false);
        let epoch = self.epoch;
        let (tx, rx) = async_channel::bounded(1);
        let clock = cx.background_executor().clone();
        let producer = cx.background_executor().spawn(async move {
            for event in [
                Event::Draft("El tren"),
                Event::Draft("El tren llegó"),
                Event::Final(FRAGMENTS[0]),
                Event::Draft("Next stop"),
                Event::Final(FRAGMENTS[1]),
                Event::Done,
            ] {
                let draft = matches!(event, Event::Draft(_));
                if tx.send(event).await.is_err() {
                    break;
                }
                if draft {
                    clock.timer(std::time::Duration::from_secs(1)).await;
                }
            }
        });
        self.session = Some(cx.spawn(async move |view, cx| {
            let _producer = producer;
            while let Ok(event) = rx.recv().await {
                let keep = view.update(cx, |this, cx| {
                    if this.epoch != epoch {
                        return false;
                    }
                    for event in std::iter::once(event)
                        .chain(std::iter::from_fn(|| rx.try_recv().ok()).take(15))
                    {
                        match event {
                            Event::Draft(text) => this.draft = Some(text),
                            Event::Final(text) => {
                                this.draft = None;
                                this.paragraphs.push(text);
                            }
                            Event::Done => {
                                this.draft = None;
                                cx.notify();
                                return false;
                            }
                        }
                    }
                    cx.notify();
                    true
                });
                if !matches!(keep, Ok(true)) {
                    break;
                }
            }
        }));
    }

    fn copy(&mut self, index: usize, cx: &mut Context<Self>) {
        self.copied = self.paragraphs.get(index).copied();
        cx.notify();
    }
}

impl Render for Pilot {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut page = div()
            .size_full()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(
                div()
                    .id("transcript")
                    .role(accesskit::Role::Heading)
                    .aria_label("Transcript")
                    .child("Transcript"),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        Button::new("replay")
                            .label("Replay sample")
                            .on_click(cx.listener(|this, _, _, cx| this.replay(cx))),
                    )
                    .child(
                        Button::new("stop")
                            .label("Stop")
                            .on_click(cx.listener(|this, _, _, cx| this.stop(cx))),
                    )
                    .child(Button::new("clear").label("Clear").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.stop(cx);
                            this.paragraphs.clear();
                            this.copied = None;
                            cx.notify();
                        },
                    ))),
            )
            .child(
                Switch::new("drafts")
                    .label("Show drafts")
                    .checked(self.preview)
                    .on_change(cx.listener(|this, value, _, cx| {
                        this.preview = *value;
                        cx.notify();
                    })),
            );
        for (i, &text) in self.paragraphs.iter().enumerate() {
            page = page.child(
                div()
                    .flex()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .id(("paragraph", i))
                            .role(accesskit::Role::Paragraph)
                            .aria_label(text)
                            .child(text),
                    )
                    .child(
                        Button::new(("copy-paragraph", i))
                            .label(format!("Copy paragraph {} to test buffer", i + 1))
                            .on_click(cx.listener(move |this, _, _, cx| this.copy(i, cx))),
                    ),
            );
        }
        if self.preview
            && let Some(draft) = self.draft
        {
            page = page.child(
                div()
                    .id("draft")
                    .role(accesskit::Role::Paragraph)
                    .aria_label(draft)
                    .child(draft),
            );
        }
        if let Some(text) = self.copied {
            let label = format!("Test buffer: {text}");
            page = page.child(
                div()
                    .id("copy-status")
                    .role(accesskit::Role::Status)
                    .aria_label(label.clone())
                    .child(label),
            );
        }
        if self.fixture && self.paragraphs.as_slice() == FRAGMENTS && self.draft.is_none() {
            let painted = self.painted.clone();
            page = page.child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, _| {
                        window.paint_quad(fill(bounds, rgb(0x3568ad)));
                        if !painted.replace(true) {
                            println!("Fixture: both paragraphs reached paint");
                            if let Some(path) = std::env::var_os("STOLAS_PILOT_PAINT_RECEIPT") {
                                std::fs::write(
                                    path,
                                    b"both ordered finals; draft empty; blue quad painted\n",
                                )
                                .expect("write fixture paint receipt");
                            }
                        }
                    },
                )
                .w(px(32.))
                .h(px(16.)),
            );
        }
        page
    }
}

fn main() {
    let fixture = std::env::args().any(|arg| arg == "--fixture");
    application().with_assets(assets::Assets).run(move |cx| {
        gpui_kit::init(cx);
        gpui_kit::open_window(WindowOptions::default(), cx, move |window, cx| {
            window.set_window_title(TITLE);
            cx.new(|cx| {
                let mut pilot = Pilot {
                    paragraphs: Vec::new(),
                    draft: None,
                    preview: true,
                    copied: None,
                    session: None,
                    epoch: 0,
                    fixture,
                    painted: Default::default(),
                };
                if fixture {
                    pilot.replay(cx);
                }
                pilot
            })
        })
        .detach_and_log_err(cx);
    });
}
