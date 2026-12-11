use crate::hold_to_type::{AuthorizedLevel, Source};
use gpui_kit::*;
use std::{
    cell::Cell,
    rc::Rc,
    sync::{Arc, Mutex},
    time::Instant,
};
pub struct Badge {
    wave: Entity<Wave>,
    _owner: Subscription,
}
impl Badge {
    pub fn new(
        wave: Entity<Wave>,
        owner: &Entity<crate::transcript::Transcript>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let handle = window.window_handle();
        let observer = cx.observe_release(owner, move |_, _, cx| {
            cx.defer(move |cx| {
                let _ = handle.update(cx, |_, w, _| w.remove_window());
            })
        });
        Self {
            wave,
            _owner: observer,
        }
    }
}
impl Render for Badge {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use gpui_kit::component::ActiveTheme;
        div()
            .id("indicator")
            .role(accesskit::Role::Status)
            .aria_label("Dictation indicator")
            .size_full()
            .flex()
            .justify_center()
            .items_center()
            .rounded_xl()
            .bg(cx.theme().background)
            .child(self.wave.clone())
    }
}

pub struct Wave {
    pub enabled: bool,
    latest: Arc<Mutex<AuthorizedLevel>>,
    active: Rc<Cell<bool>>,
    pending: Rc<Cell<bool>>,
    next: Rc<Cell<Option<Instant>>>,
    origin: Instant,
    motion: bool,
    _wake: Task<()>,
    #[cfg(feature = "fixtures")]
    paints: Rc<std::cell::RefCell<Vec<Instant>>>,
}
impl Wave {
    pub fn new(source: &Source, cx: &mut Context<Self>) -> Self {
        let latest = Arc::new(Mutex::new(AuthorizedLevel::default()));
        let (tx, rx) = async_channel::bounded(1);
        let submit = {
            let latest = latest.clone();
            move |value: AuthorizedLevel| {
                let mut last = latest.lock().expect("level slot");
                let now = Instant::now();
                let wake = last.at(now) == 0. && value.at(now) > 0.;
                *last = value;
                drop(last);
                if wake {
                    let _ = tx.try_send(());
                }
            }
        };
        #[cfg(feature = "fixtures")]
        if std::env::args().any(|a| a == "--fixture")
            && std::env::var_os("STOLAS_FIXTURE_WAVE").is_some()
        {
            let sample = submit.clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_secs(2));
                let mut level = AuthorizedLevel::default();
                let pcm: Vec<u8> = (0..320)
                    .flat_map(|i| ((i % 40 * 550 - 11000) as i16).to_le_bytes())
                    .collect();
                for _ in 0..70 {
                    level.packet(&pcm, Instant::now());
                    sample(level);
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
            });
        }
        source.on_authorized_level(submit);
        let wake = cx.spawn(async move |weak, cx| {
            while rx.recv().await.is_ok() {
                if weak
                    .update(cx, |v, cx| {
                        v.motion = motion();
                        v.active.set(true);
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        });
        Self {
            enabled: true,
            latest,
            active: Default::default(),
            pending: Default::default(),
            next: Default::default(),
            origin: Instant::now(),
            motion: motion(),
            _wake: wake,
            #[cfg(feature = "fixtures")]
            paints: Default::default(),
        }
    }
}
fn motion() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let mut enabled = 0i32;
    unsafe {
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut enabled).cast(), 0) != 0
            && enabled != 0
            && !crate::appearance_settings::high_contrast()
    }
}
impl Render for Wave {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let active = self.active.clone();
        let moving = self.enabled && self.motion && window.is_visible();
        let ink: Hsla = if crate::appearance_settings::high_contrast() {
            rgb(crate::palette::color(unsafe {
                windows_sys::Win32::Graphics::Gdi::GetSysColor(
                    windows_sys::Win32::Graphics::Gdi::COLOR_WINDOWTEXT,
                )
            }))
            .into()
        } else {
            rgb(0xf77f73).into()
        };
        let t = self.origin;
        let latest = self.latest.clone();
        let pending = self.pending.clone();
        let next = self.next.clone();
        let weak = cx.weak_entity();
        let frame = window
            .display(cx)
            .and_then(|d| d.refresh_interval())
            .unwrap_or(std::time::Duration::from_secs_f64(1. / 60.))
            .max(std::time::Duration::from_secs_f64(1. / 120.));
        #[cfg(feature = "fixtures")]
        let paints = self.paints.clone();
        canvas(
            |_, _, _| (),
            move |bounds, (), win, cx| {
                let now = Instant::now();
                let amp = latest.lock().expect("level slot").at(now);
                if !moving || amp <= 0. {
                    win.paint_quad(fill(
                        Bounds::new(
                            point(bounds.left() + px(6.), bounds.center().y - px(1.)),
                            size((bounds.size.width - px(12.)).max(px(2.)), px(2.)),
                        ),
                        ink,
                    ));
                    next.set(None);
                    if active.replace(false) {
                        #[cfg(feature = "fixtures")]
                        if let Some(path) = std::env::var_os("STOLAS_FIXTURE_WAVE") {
                            let times = paints.take();
                            let output = times.first().map_or_else(String::new, |first| {
                                times
                                    .iter()
                                    .map(|t| t.duration_since(*first).as_micros().to_string())
                                    .collect::<Vec<_>>()
                                    .join("\n")
                            });
                            std::fs::write(path, output).expect("fixture wave frame timings");
                        }
                    }
                    return;
                }
                let phase = now.duration_since(t).as_secs_f32() * 8.;
                let mut path = PathBuilder::stroke(px(2.));
                for i in 0..=48 {
                    let u = i as f32 / 48.;
                    let y =
                        (u * std::f32::consts::PI).sin().powi(2) * (u * 13. + phase).sin() * amp;
                    let p = point(
                        bounds.left() + bounds.size.width * u,
                        bounds.center().y + bounds.size.height * (0.43 * y),
                    );
                    if i == 0 {
                        path.move_to(p)
                    } else {
                        path.line_to(p)
                    }
                }
                if let Ok(path) = path.build() {
                    win.paint_path(path, ink);
                }
                #[cfg(feature = "fixtures")]
                if std::env::var_os("STOLAS_FIXTURE_WAVE").is_some() {
                    paints.borrow_mut().push(now);
                }
                if !pending.replace(true) {
                    let mut due = next.get().unwrap_or(now) + frame;
                    if due <= now {
                        due = now + frame;
                    }
                    next.set(Some(due));
                    let timer = cx
                        .background_executor()
                        .timer(due.saturating_duration_since(Instant::now()));
                    win.spawn(cx, async move |cx| {
                        timer.await;
                        pending.set(false);
                        let _ = cx.update(|window, cx| {
                            if window.is_visible() {
                                let _ = weak.update(cx, |_, cx| cx.notify());
                            }
                        });
                    })
                    .detach();
                }
            },
        )
        .w(px(68.))
        .h(px(26.))
    }
}
