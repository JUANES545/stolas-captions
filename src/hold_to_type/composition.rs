use anyhow::{Context, Result, ensure};
use std::hash::{DefaultHasher, Hash, Hasher};
use windows::{
    Win32::{
        Foundation::HWND,
        UI::{
            Accessibility::AccessibleObjectFromWindow,
            Controls::RichEdit::{ITextDocument, ITextRange},
        },
    },
    core::{BSTR, Interface},
};

// Use the editor's live range; never select the draft in order to replace it.
pub(super) struct Composition {
    doc: ITextDocument,
    owned: ITextRange,
    start: i32,
    caret: i32,
    previous: String,
    document: u64,
}
impl Composition {
    pub fn open(hwnd: windows_sys::Win32::Foundation::HWND) -> Result<Option<Self>> {
        unsafe {
            let mut raw = std::ptr::null_mut();
            if AccessibleObjectFromWindow(HWND(hwnd), 0xfffffff0, &ITextDocument::IID, &mut raw)
                .is_err()
            {
                return Ok(None);
            }
            let doc = ITextDocument::from_raw(raw);
            let sel = doc.GetSelection().context("Cannot marshal the selection")?;
            let caret = sel.GetStart()?;
            ensure!(caret == sel.GetEnd()?, "Select a single insertion point.");
            let owned = doc
                .Range(caret, caret)
                .context("Cannot marshal a live range")?;
            ensure!(
                owned.GetFont()?.GetProtected()? == 0,
                "Protected rich text; nothing captured."
            );
            if owned.GetStoryLength()? > 65_536 {
                return Ok(None);
            }
            let document = Self::stamp(&Self::snapshot(&doc)?);
            Ok(Some(Self {
                doc,
                owned,
                start: caret,
                caret,
                previous: String::new(),
                document,
            }))
        }
    }
    fn stamp(units: &[u16]) -> u64 {
        let mut hash = DefaultHasher::new();
        units.hash(&mut hash);
        hash.finish()
    }
    fn snapshot(doc: &ITextDocument) -> Result<Vec<u16>> {
        unsafe {
            let r = doc.Range(0, 0)?;
            let len = r.GetStoryLength()?;
            ensure!(
                (0..=65_536).contains(&len),
                "Editor too large for checked live revisions."
            );
            r.SetRange(0, len)?;
            Ok(r.GetText()?.to_vec())
        }
    }
    pub fn revise(
        &mut self,
        words: &str,
        final_text: bool,
        awaiting: &std::cell::Cell<super::Receipt>,
        verify: impl Fn() -> Result<()>,
    ) -> Result<()> {
        ensure!(
            !words.chars().any(char::is_control),
            "Invalid draft characters."
        );
        unsafe {
            verify()?;
            let sel = self.doc.GetSelection()?;
            let end = self.start + self.previous.encode_utf16().count() as i32;
            let mut expected = Self::snapshot(&self.doc)?;
            ensure!(
                sel.GetStart()? == self.caret
                    && sel.GetEnd()? == self.caret
                    && self.owned.GetStart()? == self.start
                    && self.owned.GetEnd()? == end
                    && self.owned.GetText()?.to_string() == self.previous
                    && self.owned.GetFont()?.GetProtected()? == 0
                    && Self::stamp(&expected) == self.document,
                "Editor or caret changed; draft left untouched."
            );
            if self.previous != words {
                ensure!(
                    self.start >= 0 && (end as usize) <= expected.len(),
                    "Unverifiable range offsets."
                );
                expected.splice(self.start as usize..end as usize, words.encode_utf16());
                verify()?;
                ensure!(
                    sel.GetStart()? == self.caret
                        && sel.GetEnd()? == self.caret
                        && self.owned.GetStart()? == self.start
                        && self.owned.GetEnd()? == end
                        && self.owned.GetText()?.to_string() == self.previous
                        && self.owned.GetFont()?.GetProtected()? == 0,
                    "Draft range changed immediately before delivery."
                );
                awaiting.set(super::Receipt::Attempted);
                self.owned.SetText(&BSTR::from(words))?;
                verify()?;
                let next = self.start + words.encode_utf16().count() as i32;
                self.owned.SetRange(self.start, next)?;
                ensure!(
                    self.owned.GetText()?.to_string() == words
                        && Self::snapshot(&self.doc)? == expected,
                    "Editor did not confirm the live draft. Check the field; no retry."
                );
                awaiting.set(super::Receipt::Confirmed);
                let caret = sel.GetStart()?;
                ensure!(
                    caret == sel.GetEnd()? && (caret == self.caret || caret == next),
                    "Caret moved during delivery."
                );
                self.caret = caret;
                self.document = Self::stamp(&expected);
                self.previous = words.to_owned();
            } else {
                awaiting.set(super::Receipt::Confirmed);
            }
            if final_text {
                self.start = self.owned.GetEnd()?;
                if self.caret != self.start {
                    verify()?;
                    ensure!(
                        sel.GetStart()? == self.caret && sel.GetEnd()? == self.caret,
                        "Caret changed; not moving it."
                    );
                    sel.SetRange(self.start, self.start)?;
                    ensure!(
                        sel.GetStart()? == self.start && sel.GetEnd()? == self.start,
                        "Editor did not confirm the insertion point."
                    );
                    self.caret = self.start;
                }
                self.owned.SetRange(self.start, self.start)?;
                self.previous.clear();
            }
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Com::*;
    use windows_sys::Win32::{
        System::{StationsAndDesktops::*, Threading::GetCurrentThreadId},
        UI::WindowsAndMessaging::*,
    };
    #[test]
    #[ignore = "requires tools/private_richedit.py with a disposable external host"]
    fn private_external_richedit() -> Result<()> {
        let name = std::env::var("STOLAS_RICH_DESKTOP")?;
        let hwnd = std::env::var("STOLAS_RICH_HWND")?.parse::<usize>()?
            as windows_sys::Win32::Foundation::HWND;
        let result: Result<String> = (|| unsafe {
            let mut buf = [0u16; 128];
            let mut len = 0;
            ensure!(
                GetUserObjectInformationW(
                    GetThreadDesktop(GetCurrentThreadId()),
                    UOI_NAME,
                    buf.as_mut_ptr().cast(),
                    256,
                    &mut len
                ) != 0
                    && name.starts_with("StolasRichEdit")
                    && String::from_utf16_lossy(&buf[..len as usize / 2 - 1]) == name
            );
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            ensure!(
                pid == std::env::var("STOLAS_RICH_PID")?.parse::<u32>()?
                    && pid != std::process::id()
            );
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            let mut c = Composition::open(hwnd)?.context("No external TOM interface")?;
            let read = || -> String {
                let mut text = [0u16; 1024];
                let n = SendMessageW(hwnd, WM_GETTEXT, text.len(), text.as_mut_ptr() as isize);
                String::from_utf16_lossy(&text[..n as usize])
            };
            if std::env::var_os("STOLAS_TOGGLE_PCM").is_some() {
                let film = std::env::var_os("STOLAS_DEMO_DIR").is_some();
                let mut frame = 0;
                if film {
                    ensure!(SendMessageW(hwnd, 0x8051, 0, 0) == 1);
                }
                let report = super::super::tests::live_toggle_audio(
                    |chunk, whole, _| {
                        c.revise(chunk, true, &Default::default(), || Ok(()))?;
                        ensure!(
                            read() == format!("Before {whole} after"),
                            "Missing native editor receipt"
                        );
                        if film {
                            frame += 1;
                            ensure!(SendMessageW(hwnd, 0x8051, frame, 0) == 1);
                        }
                        Ok(())
                    },
                    false,
                )?;
                return Ok(report);
            }
            let binding = super::super::Binding::parse("Alt+-")?.unwrap();
            for (words, final_text) in [("casa", false), ("café", false), ("café aquí", true)] {
                let simulated_hold = binding.held_with(|k| {
                    k == windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_MENU as i32
                        || !final_text
                            && k == windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_OEM_MINUS
                                as i32
                });
                c.revise(words, final_text, &Default::default(), || {
                    ensure!(simulated_hold != final_text);
                    Ok(())
                })?;
                ensure!(
                    read() == format!("Before {words} after"),
                    "Wrong document after revision"
                );
            }
            ensure!(
                c.caret == 7 + "café aquí".encode_utf16().count() as i32,
                "Insertion point did not advance to end of draft: {}",
                c.caret
            );
            SendMessageW(hwnd, windows_sys::Win32::UI::Controls::EM_SETSEL, 1, 1);
            ensure!(
                c.revise("incorrecto", false, &Default::default(), || Ok(()))
                    .is_err()
                    && read() == "Before café aquí after",
                "Moved caret was not preserved"
            );
            let mut c = Composition::open(hwnd)?.context("Lost TOM interface")?;
            c.revise("uno", false, &Default::default(), || Ok(()))?;
            let keep = c.caret;
            SendMessageW(hwnd, windows_sys::Win32::UI::Controls::EM_SETSEL, 0, 1);
            let replacement: Vec<_> = "X\0".encode_utf16().collect();
            SendMessageW(
                hwnd,
                windows_sys::Win32::UI::Controls::EM_REPLACESEL,
                1,
                replacement.as_ptr() as isize,
            );
            SendMessageW(
                hwnd,
                windows_sys::Win32::UI::Controls::EM_SETSEL,
                keep as usize,
                keep as isize,
            );
            let edited = read();
            ensure!(
                c.revise("dos", false, &Default::default(), || Ok(()))
                    .is_err()
                    && read() == edited,
                "Concurrent equal-length edit overwritten"
            );
            ensure!(
                c.revise("final", true, &Default::default(), || anyhow::bail!(
                    "simulated focus change"
                ))
                .is_err()
                    && read() == edited,
                "Focus change ignored"
            );
            let source = super::super::Source::default();
            let mut composition = Composition::open(hwnd)?.context("No fixture TOM range")?;
            let checks = std::cell::Cell::new(0);
            let draft = source.stage("partial only", true)?;
            let result = draft.write(false, |words, receipt| {
                composition.revise(words, false, receipt, || {
                    checks.set(checks.get() + 1);
                    ensure!(
                        checks.get() != 3,
                        "Synthetic focus loss immediately after TOM SetText"
                    );
                    Ok(())
                })
            });
            ensure!(result.unwrap_err().to_string() == super::super::PARTIAL);
            let head = source
                .recovery_head()
                .context("No partial draft after attempted write")?;
            ensure!(head.kind == super::super::RecoveryKind::PartialDraft);
            let after = read();
            ensure!(after.contains("partial only"));
            ensure!(source.resolve_recovery(head.id, |s| s == "partial only") == Some(true));
            ensure!(read() == after);
            Ok("RichEdit revisions confirmed; moved caret rejected. Failure after provisional SetText retained a labeled partial draft, without external reinsertion.".into())
        })();
        std::fs::write(
            std::env::var("STOLAS_RICH_RESULT")?,
            match &result {
                Ok(report) => report.clone(),
                Err(e) => format!("{e:#}"),
            },
        )?;
        result.map(|_| ())
    }
}
