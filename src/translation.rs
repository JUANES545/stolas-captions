use crate::engine::Language;
use anyhow::{Context, Result, bail, ensure};
use std::{
    io::{BufRead, BufReader, Write},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Child, ChildStdout, Command, Stdio},
    sync::{Arc, Mutex, mpsc},
};

pub fn pair(source: Language, target: Language) -> Option<&'static str> {
    match (source, target) {
        (Language::English, Language::Spanish) => Some("enes"),
        (Language::Spanish, Language::English) => Some("esen"),
        _ => None,
    }
}

pub struct Model(Child, BufReader<ChildStdout>);
impl Model {
    pub fn open(dir: &Path, pair: &str) -> Result<Self> {
        let mut child = Command::new(dir.join("node.exe"))
            .current_dir(dir)
            .args(["--no-warnings", "--no-addons", "translation.cjs", pair])
            .env_remove("NODE_OPTIONS")
            .env_remove("NODE_V8_COVERAGE")
            .creation_flags(0x08000000) // CREATE_NO_WINDOW
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .context("Local translation runtime unavailable")?;
        let out = child.stdout.take().unwrap();
        Ok(Self(child, BufReader::new(out)))
    }

    pub fn translate(&mut self, text: &str) -> Result<String> {
        let input = self.0.stdin.as_mut().unwrap();
        writeln!(input, "{}", text.replace(['\r', '\n'], " "))?;
        let mut line = String::new();
        ensure!(
            self.1.read_line(&mut line)? > 0,
            "Local translation engine stopped"
        );
        let line = line.trim_end();
        if let Some(err) = line.strip_prefix("ERR\t") {
            bail!("{err}");
        }
        Ok(line
            .strip_prefix("OK\t")
            .context("Invalid local translation response")?
            .to_owned())
    }
}
impl Drop for Model {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

type Job = (u64, String);
pub struct Worker {
    pending: Arc<Mutex<Option<Job>>>,
    wake: mpsc::SyncSender<()>,
    pub results: mpsc::Receiver<(u64, Result<String>)>,
}
impl Worker {
    pub fn new(
        dir: PathBuf,
        direction: &'static str,
        notify: impl Fn() + Send + 'static,
    ) -> Result<Self> {
        let pending = Arc::new(Mutex::new(None::<Job>));
        let slot = Arc::clone(&pending);
        let (wake, rx) = mpsc::sync_channel(1);
        let (send, results) = mpsc::channel();
        std::thread::Builder::new()
            .name("caption-translation".into())
            .spawn(move || {
                let mut model = None;
                while rx.recv().is_ok() {
                    let job = slot.lock().unwrap().take();
                    if let Some((revision, text)) = job {
                        let result = (|| {
                            if model.is_none() {
                                model = Some(Model::open(&dir, direction)?);
                            }
                            model.as_mut().unwrap().translate(&text)
                        })();
                        let failed = result.is_err();
                        if send.send((revision, result)).is_err() {
                            break;
                        }
                        notify();
                        if failed {
                            break;
                        }
                    }
                }
            })?;
        Ok(Self {
            pending,
            wake,
            results,
        })
    }

    pub fn submit(&self, revision: u64, text: &str) {
        self.pending
            .lock()
            .unwrap()
            .replace((revision, text.to_owned()));
        // One wake-up covers the newest pending revision.
        let _ = self.wake.try_send(());
    }
    pub fn discard_pending(&self) {
        self.pending.lock().unwrap().take();
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.pending.lock().unwrap().take();
    }
}
