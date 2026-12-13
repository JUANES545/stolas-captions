use super::*;
#[test]
fn language_hint_requires_the_immediately_preceding_segment_of_this_hold() {
    let mut clip = Clip::fixture(vec![1; 10]);
    let first = clip.key();
    assert!(!clip.follows(&first));
    clip.generation = 1;
    assert!(clip.follows(&first));
    let other = Clip::fixture(vec![1; 10]);
    assert!(!clip.follows(&other.key()));
    assert!(!other.follows(&clip.key()));
    clip.generation = 2;
    assert!(!clip.follows(&first));
}
#[test]
fn stable_browser_segments_can_arrive_between_toggle_presses() {
    for mode in [Mode::Toggle, Mode::Hold] {
        assert!(!mode.browser_ready(true, true, false));
        assert_eq!(mode.browser_ready(true, true, true), mode == Mode::Toggle);
        assert!(!mode.browser_ready(true, false, true));
        assert!(!mode.browser_ready(false, false, false));
        assert!(mode.browser_ready(false, false, true));
    }
}
use std::{
    process::{Child, Command},
    time::Instant,
};
use windows::Win32::UI::Accessibility::{IUIAutomationValuePattern, UIA_ValuePatternId};
use windows_sys::Win32::UI::Controls::{EM_SETLIMITTEXT, EM_SETPASSWORDCHAR, EM_SETSEL};
pub(super) static FIXTURE_PID: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

// Only called by the private desktop hosts. Capture and keyboard state are simulated;
// packet clipping, segmentation, ASR and the receiving editor are real.
pub(super) fn live_toggle_audio(
    mut append: impl FnMut(&str, &str, bool) -> Result<()>,
    web: bool,
) -> Result<String> {
    use crate::engine::{Engine, Language};
    let pcm = fs::read(std::env::var("STOLAS_TOGGLE_PCM")?)?;
    let voice = pcm.chunks_exact(320).collect::<Vec<_>>();
    let first = voice
        .iter()
        .position(|f| crate::audio::has_signal(f))
        .context("Silent fixture")?;
    let last = voice
        .iter()
        .rposition(|f| crate::audio::has_signal(f))
        .unwrap();
    let phrase = voice[first..=last].concat();
    ensure!(phrase.len() < 96_000, "Use a short fixture phrase");
    let mode = Mode::Toggle;
    ensure!(
        mode.action(false, true, true) == (false, true)
            && mode.action(true, false, false) == (true, false)
    );
    let source = Source::default();
    source.select(Some(crate::targets::AudioSource::EntirePc));
    source.accept(hold(0, 0).tag, SECOND, false)?;
    let mut engine =
        Engine::load(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("portable-streaming"))?;
    let mut text = String::new();
    let mut boundaries = Vec::new();
    let mut stamp = SECOND;
    // One pause boundary, a continuous four-second passage, then a short stop tail.
    let stream = if let Some(dir) = std::env::var_os("STOLAS_DEMO_DIR") {
        [
            phrase.clone(),
            vec![0; 19_200],
            fs::read(PathBuf::from(&dir).join("es.pcm"))?,
            vec![0; 19_200],
            phrase.clone(),
        ]
        .concat()
    } else {
        [
            phrase.clone(),
            vec![0; 19_200],
            phrase.iter().copied().cycle().take(128_000).collect(),
            phrase.clone(),
        ]
        .concat()
    };
    for frame in stream.chunks(3200).chain(std::iter::once(&[][..])) {
        let stopping = frame.is_empty();
        if stopping {
            ensure!(
                boundaries.len() >= 2,
                "Fewer than two live receipts before second F8"
            );
            ensure!(mode.action(true, true, true) == (false, false));
            source.0.lock().unwrap().holds[0].closed = true;
        } else {
            source.packet(stamp, frame);
            stamp += (frame.len() / 2) as u64 * FRAME;
            source.0.lock().unwrap().holds[0].confirmed = stamp;
        }
        for clip in source.drain(stamp, stopping).0 {
            ensure!(!clip.provisional);
            let words = engine
                .decode(&clip.pcm, Some(Language::Spanish), None, "")?
                .1
                .require_clean()?;
            let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
            if words.is_empty() {
                continue;
            }
            ensure!(
                !web || mode.browser_ready(!stopping, !stopping, true),
                "Stable ASR segment blocked until second F8"
            );
            let chunk = if text.is_empty() {
                words
            } else {
                format!(" {words}")
            };
            text.push_str(&chunk);
            append(&chunk, &text, stopping)?;
            boundaries.push((clip.generation, (stamp - SECOND) / 10_000, stopping));
        }
    }
    ensure!(
        text.contains('é') || text.contains('í') || text.contains('á'),
        "Expected accented Spanish receipt"
    );
    ensure!(
        boundaries.last().is_some_and(|b| b.2) && source.drain(stamp, true).0.is_empty(),
        "Missing or duplicate stop tail"
    );
    Ok(format!("generation/audio-ms/after-stop: {boundaries:?}"))
}

#[test]
fn indicator_follows_only_the_active_hold_even_before_capture_is_ready() {
    let src = Source::default();
    let h = hold(0, 4 * SECOND);
    let ticket = Arc::downgrade(&h.tag);
    assert_eq!(
        phase_for(&ticket, Some(&h.tag), true),
        Some(Phase::Listening)
    );
    src.0.lock().unwrap().holds.push_back(h);
    src.packet(0, &vec![1; 128000]);
    let clips = src.drain(5 * SECOND, true).0;
    assert_eq!(clips.len(), 1);
    assert_eq!(phase_for(&ticket, None, true), None);
    assert_eq!(phase_for(&ticket, Some(&hold(0, 0).tag), true), None);
    assert_eq!(phase_for(&ticket, Some(&clips[0].tag), false), None);
    assert_eq!(phase_for(&ticket, None, false), None);
    clips[0].tag.valid.store(false, Ordering::Release);
    assert_eq!(phase_for(&ticket, None, true), None);
    drop(clips);
    assert!(ticket.upgrade().is_none());
    assert_eq!(phase_for(&ticket, None, true), None);
}

#[test]
fn preview_uses_only_confirmed_hold_pcm_and_never_queues_the_same_revision() {
    let s = Source::default();
    let start = SECOND;
    let frame = vec![44u8; 32_000];
    let mut h = hold(start, start + SECOND);
    h.packets.push_back((start - 2 * FRAME, vec![77; 4]));
    s.0.lock().unwrap().holds.push_back(h);
    s.packet(start, &frame);
    assert!(s.drain(start + SECOND, false).0.is_empty());
    assert!(s.0.lock().unwrap().level.at(Instant::now()) > 0.);
    s.0.lock().unwrap().holds[0].compose = false;
    assert!(s.preview_clip().is_none());
    s.0.lock().unwrap().holds[0].compose = true;
    let a = s.preview_clip().unwrap();
    assert!(a.provisional && a.pcm == frame);
    assert!(s.preview_clip().is_none());
    s.0.lock().unwrap().holds[0].confirmed += SECOND;
    s.packet(start + SECOND, &frame);
    s.drain(start + 2 * SECOND, false);
    let b = s.preview_clip().unwrap();
    assert!(!b.matches(&a.key()));
    s.0.lock().unwrap().holds[0].closed = true;
    let final_clip = s.drain(start + 3 * SECOND, true).0.pop().unwrap();
    assert!(!final_clip.provisional && final_clip.matches(&b.key()));
    assert!(s.preview_clip().is_none());
}

#[test]
#[ignore = "uses only file-generated Spanish PCM, see Test-Translation.ps1"]
fn held_span_decodes_before_synthetic_release() -> Result<()> {
    use crate::engine::{Engine, Language};
    let audio = fs::read(PathBuf::from(std::env::var("STOLAS_TEST_PCM")?).join("es.pcm"))?;
    let mut engine =
        Engine::load(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("portable-streaming"))?;
    let source = Source::default();
    let binding = Binding::parse("Alt+-")?.unwrap();
    source
        .0
        .lock()
        .unwrap()
        .holds
        .push_back(hold(SECOND, SECOND));
    let mut drafts = 0;
    for (i, frame) in audio.chunks(32000).enumerate() {
        ensure!(binding.held_with(|k| k == VK_MENU as i32 || k == VK_OEM_MINUS as i32));
        source.0.lock().unwrap().holds[0].confirmed =
            SECOND + i as u64 * SECOND + (frame.len() / 2) as u64 * FRAME;
        source.packet(SECOND + i as u64 * SECOND, frame);
        let (finals, _) = source.drain(SECOND + (i + 1) as u64 * SECOND, false);
        ensure!(
            finals.is_empty(),
            "Unexpected pause in this short speech fixture"
        );
        if let Some(d) = source.preview_clip() {
            if !engine
                .decode(&d.pcm, Some(Language::Spanish), None, "")?
                .1
                .require_clean()?
                .is_empty()
            {
                drafts += 1;
            }
        }
    }
    ensure!(
        drafts >= 2,
        "Expected at least two nonempty ASR drafts during the synthetic hold"
    );
    let (finals, _) = source.drain(10 * SECOND, true);
    ensure!(
        finals.len() == 1
            && !finals[0].provisional
            && engine
                .decode(&finals[0].pcm, Some(Language::Spanish), None, "")?
                .1
                .require_clean()?
                .to_lowercase()
                .contains("tren")
    );
    Ok(())
}
fn hold(start: u64, confirmed: u64) -> Hold {
    Hold {
        packet_floor: start,
        tag: Arc::new(Ticket {
            valid: Arc::new(AtomicBool::new(true)),
        }),
        start,
        confirmed,
        closed: false,
        packets: VecDeque::new(),
        pcm: Vec::new(),
        last_voice: 0,
        segment: 0,
        preview_bytes: 0,
        compose: true,
    }
}

#[test]
fn release_is_once_even_with_pending_delivery_or_no_words() {
    for (binding, key, modifier) in [("Alt+-", VK_OEM_MINUS, Some(VK_MENU)), ("F8", VK_F8, None)] {
        let binding = Binding::parse(binding).unwrap().unwrap();
        let mut active = Some(hold(0, 0).tag);
        assert!(binding.held_with(|k| k == key as i32 || modifier.is_some_and(|m| k == m as i32)));
        let down = binding.held_with(|k| modifier.is_some_and(|m| k == m as i32));
        assert!(!down);
        assert!(release_cue(&mut active, down, false, true, true, false));
        assert!(!release_cue(&mut active, down, false, true, true, false));
    }
}

#[test]
fn trigger_modes_distinguish_taps_from_held_key_polls() {
    let mut last = None;
    assert!(distinct_tap(&mut last, u32::MAX - 5));
    assert!(!distinct_tap(&mut last, 0));
    assert!(distinct_tap(&mut last, 24));
    for mode in [Mode::Hold, Mode::Toggle] {
        let mut active = false;
        let mut transitions = vec![];
        for (i, (press, down)) in [
            (true, true),
            (false, true),
            (false, true),
            (false, false),
            (false, false),
            (true, true),
            (false, true),
            (false, false),
        ]
        .into_iter()
        .enumerate()
        {
            let (keep, start) = mode.action(active, press, down);
            if active && !keep {
                transitions.push((i, false));
            }
            if start {
                transitions.push((i, true));
            }
            active = keep || start;
        }
        assert_eq!(
            transitions,
            if mode == Mode::Hold {
                vec![(0, true), (3, false), (5, true), (7, false)]
            } else {
                vec![(0, true), (5, false)]
            }
        );
    }
    assert_eq!(Mode::Toggle.action(false, true, false), (false, true));
    assert_eq!(Mode::Toggle.action(true, true, false), (false, false));
    assert_eq!(Mode::Hold.action(false, true, false), (false, false));
}
#[test]
fn release_cues_ignore_late_delivery_and_cancelled_intervals() {
    for pending in [false, true] {
        let mut active = Some(hold(0, 0).tag);
        let late = pending.then(|| active.as_ref().unwrap().clone());
        assert!(release_cue(&mut active, false, false, true, true, false));
        drop(late);
        assert!(!release_cue(&mut active, false, false, true, true, false));
    }
    for (valid, down, repeat, captured, focus, muted) in [
        (false, false, false, true, true, false),
        (true, true, true, true, true, false),
        (true, false, false, false, true, false),
        (true, false, false, true, false, false),
        (true, false, false, true, true, true),
    ] {
        let mut active = Some(hold(0, 0).tag);
        active
            .as_ref()
            .unwrap()
            .valid
            .store(valid, Ordering::Release);
        assert!(!release_cue(
            &mut active,
            down,
            repeat,
            captured,
            focus,
            muted
        ));
    }
}

#[test]
fn cold_decoder_receives_whole_short_clip_after_capture_finishes() {
    let s = Source::default();
    s.select(Some(crate::targets::AudioSource::EntirePc));
    let tag = hold(0, 0).tag;
    s.accept(tag.clone(), 10 * FRAME, false).unwrap();
    assert!(s.events().0);
    s.ready();
    let pcm: Vec<_> = (40i16..60).flat_map(i16::to_le_bytes).collect();
    s.packet(7 * FRAME, &pcm);
    {
        let mut state = s.0.lock().unwrap();
        let h = state.holds.front_mut().unwrap();
        h.confirmed = 19 * FRAME;
        h.closed = true;
    }
    let (clips, _) = s.drain(SECOND, false);
    assert!(s.finish_if_empty());
    assert_eq!(clips[0].pcm, pcm[6..24]);
    assert!(s.accept(hold(0, 0).tag, SECOND, false).is_err());
    s.seal(true);
    assert!(!clips[0].is_valid());
    assert!(!s.held());
}

#[test]
fn toggle_keeps_pcm_after_keyup_then_drains_once_without_restarting() {
    let src = Source::default();
    src.select(Some(crate::targets::AudioSource::EntirePc));
    let tag = hold(0, 0).tag;
    src.accept(tag.clone(), SECOND, false).unwrap();
    assert!(src.events().0);
    src.ready();
    let (keep, start) = Mode::Toggle.action(true, false, false);
    assert!(keep && !start);
    src.0.lock().unwrap().holds[0].confirmed = 2 * SECOND;
    let pcm = vec![22; 32_000];
    src.packet(SECOND, &pcm);
    let (keep, start) = Mode::Toggle.action(true, true, true);
    assert!(!keep && !start);
    src.0.lock().unwrap().holds[0].closed = true;
    let (clips, _) = src.drain(3 * SECOND, false);
    assert_eq!(clips.len(), 1);
    assert_eq!(clips[0].pcm, pcm);
    assert!(src.finish_if_empty());
    assert!(src.accept(hold(0, 0).tag, 3 * SECOND, false).is_err());
    src.finished();
    src.accept(hold(0, 0).tag, 4 * SECOND, false).unwrap();
    src.seal(true);
    assert!(!src.held() && !clips[0].is_valid());
}

#[test]
fn clips_only_confirmed_frames_and_flushes_after_release() {
    let s = Source::default();
    s.0.lock()
        .unwrap()
        .holds
        .push_back(hold(10 * FRAME, 13 * FRAME));
    let pcm: Vec<_> = (100i16..120).flat_map(i16::to_le_bytes).collect();
    s.packet(4 * FRAME, &pcm);
    assert!(s.drain(14 * FRAME, false).0.is_empty());
    {
        let mut state = s.0.lock().unwrap();
        let h = state.holds.front_mut().unwrap();
        h.confirmed = 17 * FRAME;
        h.closed = true;
    }
    let clips = s.drain(SECOND, false).0;
    assert_eq!(clips.len(), 1);
    assert_eq!(clips[0].pcm, pcm[12..26]);
    assert!(s.drain(SECOND, false).0.is_empty());
}

#[test]
fn active_hold_streams_and_cancelled_hold_drops() {
    let s = Source::default();
    s.0.lock().unwrap().holds.push_back(hold(0, 4 * SECOND));
    s.packet(0, &vec![1; 128000]);
    let clips = s.drain(4 * SECOND, false).0;
    assert_eq!(clips.len(), 1);
    clips[0].tag.valid.store(false, Ordering::Release);
    s.packet(4 * SECOND, &[42; 8]);
    assert!(s.drain(5 * SECOND, true).0.is_empty());
}

#[test]
fn quiet_onset_stays_inside_shortcut_bounds() {
    let s = Source::default();
    let start = 2 * SECOND;
    s.0.lock()
        .unwrap()
        .holds
        .push_back(hold(start, start + 8 * FRAME));
    let quiet: Vec<_> = (1i16..=7).flat_map(i16::to_le_bytes).collect();
    s.packet(start - 3 * FRAME, &quiet);
    assert!(s.drain(start + 4 * FRAME, false).0.is_empty());
    let speech: Vec<_> = (40i16..=47).flat_map(i16::to_le_bytes).collect();
    s.packet(start + 4 * FRAME, &speech);
    let clips = s.drain(start + SECOND, true).0;
    assert_eq!(clips.len(), 1);
    assert_eq!(clips[0].pcm, [&quiet[6..], &speech[..8]].concat());
}

#[test]
fn shortcut_rejects_typing_and_reserved_keys() {
    for bad in [
        "A",
        "1",
        "Shift+A",
        "Alt+F4",
        "Ctrl+F12",
        "Win+F1",
        "Shift+F8",
        "Ctrl+Ctrl+F8",
        "-",
        "Ctrl+Shift+_",
    ] {
        assert!(Binding::parse(bad).is_err(), "{bad}");
    }
    assert!(Binding::parse("Ctrl+Shift+F8").unwrap().is_some());
    for (key, mods, name) in [
        (0x41, MOD_CONTROL, "Ctrl+A"),
        (0x37, MOD_ALT | MOD_SHIFT, "Alt+Shift+7"),
        (VK_F8 as u32, 0, "F8"),
        (VK_OEM_MINUS as u32, MOD_CONTROL | MOD_SHIFT, "Ctrl+Shift+-"),
    ] {
        assert_eq!(Binding::shortcut_name(key, mods).unwrap(), name);
        let saved = Binding::parse(name).unwrap().unwrap();
        assert_eq!((saved.key, saved.mods), (key, mods));
    }
    for key in ["F8", "F13", "F24"] {
        assert!(Binding::parse(key).unwrap().is_some());
    }
    for key in ["F4", "F12", "F25", "Shift+F13"] {
        assert!(Binding::parse(key).is_err());
    }
    assert!(Binding::shortcut_name(VK_SUBTRACT as u32, MOD_CONTROL | MOD_SHIFT).is_err());
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
const FIXTURE_TITLE: &str = "StolasCaptions isolated shortcut fixture";

unsafe extern "system" fn activate_fixture(hwnd: HWND, pid: isize) -> i32 {
    let mut owner = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, &mut owner);
        if owner == pid as u32 && IsWindowVisible(hwnd) != 0 {
            let mut title = [0u16; 256];
            let n = GetWindowTextW(hwnd, title.as_mut_ptr(), title.len() as i32);
            if String::from_utf16_lossy(&title[..n as usize]).contains(FIXTURE_TITLE) {
                SetForegroundWindow(hwnd);
                return 0;
            }
        }
    }
    1
}

#[test]
#[ignore = "child process for synthetic_fields"]
fn fixture_editor() {
    assert_eq!(std::env::var("STOLAS_FIXTURE_CHILD").as_deref(), Ok("1"));
    unsafe {
        let win = CreateWindowExW(
            WS_EX_TOPMOST,
            wide("STATIC").as_ptr(),
            wide(FIXTURE_TITLE).as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            80,
            80,
            480,
            200,
            null_mut(),
            null_mut(),
            null_mut(),
            std::ptr::null(),
        );
        assert!(!win.is_null());
        let edit = CreateWindowExW(
            0,
            wide("EDIT").as_ptr(),
            wide("").as_ptr(),
            WS_VISIBLE | WS_CHILD,
            5,
            5,
            410,
            80,
            win,
            null_mut(),
            null_mut(),
            std::ptr::null(),
        );
        assert!(!edit.is_null());
        SetForegroundWindow(win);
        SetFocus(edit);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if msg.message == WM_APP + 1 {
                SetFocus(win);
                SetFocus(edit);
            } else {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}

struct Fixture(Child);
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
struct Profile(PathBuf);
impl Drop for Profile {
    fn drop(&mut self) {
        for _ in 0..10 {
            if fs::remove_dir_all(&self.0).is_ok() {
                return;
            }
            thread::sleep(Duration::from_millis(100));
        }
        eprintln!(
            "Could not remove synthetic browser profile: {}",
            self.0.display()
        );
    }
}

struct Keys;
impl Keys {
    fn send(down: bool) -> Result<()> {
        let keys = if down {
            [VK_CONTROL, VK_SHIFT, VK_OEM_MINUS]
        } else {
            [VK_OEM_MINUS, VK_SHIFT, VK_CONTROL]
        };
        let input = keys.map(|vk| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    dwFlags: if down { 0 } else { KEYEVENTF_KEYUP },
                    ..Default::default()
                },
            },
        });
        ensure!(
            unsafe { SendInput(3, input.as_ptr(), std::mem::size_of::<INPUT>() as i32) } == 3,
            "Synthetic shortcut refused."
        );
        Ok(())
    }
}
impl Drop for Keys {
    fn drop(&mut self) {
        let _ = Self::send(false);
    }
}

#[test]
#[ignore = "interactive desktop; opens only a dedicated test editor or isolated browser profile"]
fn synthetic_fields() -> Result<()> {
    let browser = std::env::var_os("STOLAS_TEST_CHROME");
    let dir = std::env::temp_dir().join(format!("wt-shortcut-test-{}", std::process::id()));
    let _profile = if browser.is_some() {
        fs::create_dir(&dir)?;
        Some(Profile(dir.clone()))
    } else {
        None
    };
    let mut child = if let Some(exe) = &browser {
        let page = dir.join("editor.html");
        fs::write(
            &page,
            format!(
                "<meta charset=utf-8><title>{FIXTURE_TITLE}</title><textarea aria-label='Fixture editor' autofocus></textarea><input type=password aria-label='Fixture password'><script>const e=document.querySelector('textarea'); e.oninput=()=>{{if(e.value.endsWith(' final'))setTimeout(()=>document.querySelector('input').focus(),800)}}</script>"
            ),
        )?;
        Command::new(exe)
            .args([
                "--no-first-run",
                "--no-default-browser-check",
                "--disable-sync",
                "--disable-background-networking",
                "--disable-extensions",
                "--force-renderer-accessibility",
            ])
            .arg(format!("--user-data-dir={}", dir.join("profile").display()))
            .arg(format!(
                "--app=file:///{}",
                page.display().to_string().replace('\\', "/")
            ))
            .spawn()?
    } else {
        Command::new(std::env::current_exe()?)
            .args([
                "--ignored",
                "--exact",
                "hold_to_type::tests::fixture_editor",
            ])
            .env("STOLAS_FIXTURE_CHILD", "1")
            .spawn()?
    };
    let pid = child.id();
    ensure!(child.try_wait()?.is_none(), "Fixture closed.");
    let mut fixture = Fixture(child);
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
    }
    let _com = Com;
    let uia: IUIAutomation =
        unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)? };
    let deadline = Instant::now() + Duration::from_secs(12);
    let mut diag = String::new();
    let dest = loop {
        unsafe {
            let top = GetForegroundWindow();
            let mut fg_pid = 0;
            GetWindowThreadProcessId(top, &mut fg_pid);
            if fg_pid == pid {
                match Destination::capture(&uia) {
                    Ok(d) if d.belongs_to(pid) => break d,
                    Err(e) => diag = format!("{e:#}"),
                    _ => (),
                }
            } else {
                EnumWindows(Some(activate_fixture), pid as isize);
            }
        }
        ensure!(
            fixture.0.try_wait()?.is_none(),
            "Fixture process exited before presenting its editor."
        );
        ensure!(
            Instant::now() < deadline,
            "Dedicated fixture {pid} not focused/accessible: {diag}"
        );
        thread::sleep(Duration::from_millis(100));
    };
    // Both the stored HWND and UIA identity belong to this freshly spawned process.
    let read = || -> Result<String> {
        unsafe {
            let el = uia.GetFocusedElement()?;
            ensure!(
                el.CurrentProcessId()? as u32 == pid
                    && dest.belongs_to(pid)
                    && Destination::capture(&uia)?.belongs_to(pid),
                "Fixture lost focus."
            );
            let value: IUIAutomationValuePattern = el.GetCurrentPatternAs(UIA_ValuePatternId)?;
            Ok(value.CurrentValue()?.to_string())
        }
    };
    let voice = if let Ok(wav) = std::env::var("STOLAS_TEST_PCM") {
        fs::read(wav)?
    } else {
        vec![1; 128000]
    };
    ensure!(
        voice.len() == 128000,
        "Expected exactly four seconds of 16 kHz mono s16le."
    );
    let mut engine = std::env::var_os("STOLAS_TEST_ENGINE")
        .map(|p| crate::engine::Engine::load(&PathBuf::from(p)))
        .transpose()?;
    let s = Source::default();
    let controller = Controller {
        mode: Cell::new(Mode::Hold),
        source: s.clone(),
        file: dir.join("unused"),
        binding: Mutex::new(DEFAULT_SHORTCUT.into()),
        worker: Mutex::new(None),
    };
    s.select(Some(crate::targets::AudioSource::EntirePc));
    s.ready();
    s.mute(true);
    FIXTURE_PID.store(pid, Ordering::Release);
    controller.arm(true)?;
    assert!(
        Binding::parse(DEFAULT_SHORTCUT)?
            .unwrap()
            .register()
            .is_err(),
        "occupied shortcut"
    );
    ensure!(
        Destination::capture(&uia)?.belongs_to(pid),
        "Fixture lost focus."
    );
    ensure!(
        [VK_CONTROL, VK_SHIFT, VK_OEM_MINUS]
            .iter()
            .all(|&k| unsafe { GetAsyncKeyState(k as i32) >= 0 }),
        "Physical shortcut already held."
    );
    let keys = Keys;
    Keys::send(true)?;
    let deadline = Instant::now() + Duration::from_secs(2);
    let start = loop {
        if let Some(h) = s.0.lock().unwrap().holds.front() {
            if h.confirmed > h.start {
                break h.confirmed;
            }
        }
        ensure!(
            Instant::now() < deadline,
            "No registered shortcut interval."
        );
        thread::sleep(Duration::from_millis(10));
    };
    thread::sleep(Duration::from_millis(4050));
    s.packet(start, &voice);
    let clip = s.drain(clock(), false).0.pop().context("No live clip.")?;
    let first = if let Some(engine) = engine.as_mut() {
        engine
            .decode(&clip.pcm, None, None, "")?
            .1
            .require_clean()?
    } else {
        "Prueba número uno".into()
    };
    ensure!(!first.is_empty());
    s.deliver(clip, first.clone())?;
    thread::sleep(Duration::from_millis(400));
    if browser.is_some() {
        assert!(
            read()?.is_empty(),
            "Do not type in Chromium while modifiers are down"
        );
    } else {
        assert_eq!(read()?, first, "live text before release");
    }
    drop(keys);
    thread::sleep(Duration::from_millis(230));
    let end = {
        let st = s.0.lock().unwrap();
        let h = st.holds.front().context("Missing hold")?;
        ensure!(h.closed, "Release not detected.");
        h.confirmed
    };
    s.packet(end - 2 * FRAME, &[30, 0, 45, 0, 60, 0, 75, 0]);
    let last = s.drain(clock(), false).0.pop().context("No tail.")?;
    assert_eq!(last.pcm, [30, 0, 45, 0]);
    let tag = last.tag.clone();
    s.deliver(last, "final".into())?;
    thread::sleep(Duration::from_millis(400));
    assert_eq!(
        read()?,
        format!("{first} final"),
        "release tail without replacing existing text"
    );
    if browser.is_none() {
        unsafe {
            let top = GetForegroundWindow();
            let mut info = GUITHREADINFO {
                cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
                ..Default::default()
            };
            ensure!(
                GetGUIThreadInfo(GetWindowThreadProcessId(top, null_mut()), &mut info) != 0
                    && Destination::capture(&uia)?.belongs_to(pid)
            );
            let field = info.hwndFocus;
            let before = read()?;
            SendMessageW(field, EM_SETLIMITTEXT, before.encode_utf16().count() + 1, 0);
            let receipt = dest.insert(s.stage("abc", false)?, &uia, false, || true);
            let after = read()?;
            eprintln!(
                "capacity probe: acknowledged={}, inserted_utf16_units={}",
                receipt.is_ok(),
                after.encode_utf16().count() - before.encode_utf16().count()
            );
            assert!(receipt.is_err(), "do not acknowledge truncated input");
            assert_eq!(after, before, "do not insert a partial word");
            SendMessageW(field, EM_SETSEL, 0, 3);
            assert!(
                Destination::capture(&uia).is_err(),
                "selected text must not be overwritten"
            );
            SendMessageW(field, EM_SETSEL, 0, 0);
            SendMessageW(field, EM_SETPASSWORDCHAR, 42, 0);
            assert!(Destination::capture(&uia).is_err(), "password field");
            SendMessageW(field, EM_SETPASSWORDCHAR, 0, 0);
            PostMessageW(top, WM_APP + 1, 0, 0);
        }
    } else {
        thread::sleep(Duration::from_millis(650));
        assert!(Destination::capture(&uia).is_err(), "HTML password field");
    }
    thread::sleep(Duration::from_millis(200));
    assert!(
        !tag.valid.load(Ordering::Acquire),
        "focus event cancels outstanding delivery"
    );
    controller.arm(false)?;
    eprintln!("synthetic field pid={pid}, before release={first:?}, tail=\" final\"");
    drop(fixture);
    Ok(())
}
#[test]
fn recovery_orders_two_failures_before_ui_drain() {
    let src = Source::default();
    for words in ["A", "B"] {
        src.fixture_uncertain(words);
    }
    let a = src.recovery_head().unwrap();
    assert_eq!(a.count, 2);
    src.seal(true);
    src.finished();
    let mut transcript = String::new();
    assert_eq!(src.resolve_recovery(a.id, |_| false), Some(false));
    assert_eq!(
        src.resolve_recovery(a.id, |words| {
            assert_eq!(
                src.resolve_recovery(a.id, |_| panic!("reentrant append")),
                None
            );
            transcript.push_str(words);
            true
        }),
        Some(true)
    );
    assert_eq!(src.resolve_recovery(a.id, |_| panic!("stale ID")), None);
    let b = src.recovery_head().unwrap();
    assert!(b.id > a.id && b.count == 1);
    assert_eq!(
        src.resolve_recovery(b.id, |words| {
            transcript.push_str(words);
            true
        }),
        Some(true)
    );
    assert_eq!(transcript, "AB");
    assert!(src.recovery_head().is_none());
}

#[test]
fn recovery_reserves_room_before_write_and_blocks_admission_when_full() {
    let src = Source::default();
    src.select(Some(crate::targets::AudioSource::EntirePc));
    let too_large = "é".repeat(recovery::FRAGMENT_BYTES / 2 + 1);
    assert!(src.stage(&too_large, false).is_err());
    assert!(
        src.stage("preview", true)
            .unwrap()
            .write(false, |_, _| bail!("before writing"))
            .is_err()
    );
    assert!(src.recovery_head().is_none());
    for _ in 1..8 {
        src.fixture_uncertain("fragment");
    }
    let last = "x".repeat(recovery::FRAGMENT_BYTES);
    let result = src.stage(&last, false).unwrap().write(false, |_, receipt| {
        assert_eq!(
            src.stage("busy", false).err().unwrap().to_string(),
            recovery::BUSY
        );
        receipt.set(Receipt::Attempted);
        bail!("Synthetic receipt failure")
    });
    assert_eq!(result.unwrap_err().to_string(), UNCERTAIN);
    let oldest = src.recovery_head().unwrap();
    assert_eq!(oldest.warning(), RECOVERY_FULL);
    assert_eq!(oldest.count, 8);
    assert_eq!(src.fixture_press().unwrap_err().to_string(), recovery::FULL);
    assert_eq!(
        src.stage("overflow", false).err().unwrap().to_string(),
        RECOVERY_FULL
    );
    assert_eq!(src.recovery_head().unwrap().id, oldest.id);
    src.resolve_recovery(oldest.id, |_| true).unwrap();
    src.fixture_press().unwrap();
    src.stage("confirmed", false)
        .unwrap()
        .write(false, |_, receipt| {
            receipt.set(Receipt::Confirmed);
            Ok(())
        })
        .unwrap();
    assert_eq!(src.recovery_head().unwrap().count, 7);
}

#[test]
fn recovery_keeps_buffer_and_queued_final_in_order_on_receiver_shutdown() -> Result<()> {
    let src = Source::default();
    let (tx, rx) = mpsc::channel();
    src.0.lock().unwrap().output = Some(tx);
    let mut buffer = BrowserBuffer::default();
    let tag = Clip::fixture(Vec::new()).tag;
    buffer.push(&tag, src.stage("A", false)?)?;
    buffer.push(&tag, src.stage("tail", false)?)?;
    let sender = src.clone();
    let thread = thread::spawn(move || sender.deliver(Clip::fixture(Vec::new()), "B".into()));
    let handoff = rx.recv_timeout(Duration::from_secs(2))?;
    drop(handoff); // Accepted by the monitor, not yet attempted.
    assert!(thread.join().unwrap().is_err());
    assert!(src.recovery_head().is_none());
    drop(buffer); // Outstanding browser final, not yet attempted.
    for words in ["A tail", "B"] {
        let head = src.recovery_head().unwrap();
        assert_eq!(head.kind, RecoveryKind::NotSent);
        assert_eq!(src.resolve_recovery(head.id, |s| s == words), Some(true));
        assert_eq!(src.resolve_recovery(head.id, |_| panic!("duplicate")), None);
    }
    assert!(src.recovery_head().is_none());
    Ok(())
}

#[test]
fn recovery_preserves_both_sides_of_buffer_overflow_without_writing() -> Result<()> {
    let source = Source::default();
    let tag = Clip::fixture(Vec::new()).tag;
    let mut buffer = BrowserBuffer::default();
    let max = "x".repeat(recovery::FRAGMENT_BYTES);
    buffer.push(&tag, source.stage(&max, false)?)?;
    assert!(buffer.push(&tag, source.stage("tail", false)?).is_err());
    for expected in [max.as_str(), "tail"] {
        let head = source.recovery_head().unwrap();
        assert_eq!(head.kind, RecoveryKind::NotSent);
        assert_eq!(
            source.resolve_recovery(head.id, |s| s == expected),
            Some(true)
        );
    }
    // A verified text receipt followed by a caret/metadata error is not an unsent fragment.
    for (state, message) in [
        (Receipt::NotSent, DRAFT_STOPPED),
        (Receipt::Confirmed, DRAFT_WRITTEN),
    ] {
        let err = source
            .stage("draft", true)?
            .write(false, |_, receipt| {
                receipt.set(state);
                bail!("Synthetic draft interruption")
            })
            .unwrap_err();
        assert_eq!(err.to_string(), message);
        assert!(source.recovery_head().is_none());
    }
    assert!(
        source
            .stage("verified", false)?
            .write(false, |_, receipt| {
                receipt.set(Receipt::Confirmed);
                bail!("Caret verification failed after text receipt")
            })
            .is_err()
    );
    assert!(source.recovery_head().is_none());
    Ok(())
}
#[test]
fn ui_delivery_feedback_requires_a_confirmed_nonempty_final() {
    let source = Source::default();
    source.report_confirmed_delivery();
    for (provisional, receipt, text, ok) in [
        (true, Receipt::Confirmed, "draft", true),
        (false, Receipt::Confirmed, " ", true),
        (false, Receipt::Attempted, "uncertain", false),
        (false, Receipt::Confirmed, "final", true),
    ] {
        let result = source
            .stage(text, provisional)
            .unwrap()
            .write(false, |_, r| {
                r.set(receipt);
                anyhow::ensure!(ok, "Synthetic rejection");
                Ok(())
            });
        assert_eq!(result.is_ok(), ok);
        assert_eq!(
            source.events().1.contains(&DELIVERY_CONFIRMED.to_string()),
            text == "final"
        );
    }
}
