use anyhow::{Context, Result};
use std::path::{Path, PathBuf};

pub fn directory() -> Result<PathBuf> {
    let root = std::env::var_os("LOCALAPPDATA").context("LocalAppData unavailable")?;
    select(Path::new(&root))
}

fn select(root: &Path) -> Result<PathBuf> {
    let current = root.join("StolasCaptions");
    let legacy = root.join("WindowTranscriber");
    for dir in [&current, &legacy] {
        for file in [
            "main-opacity.txt",
            "spoken-language.txt",
            "caption-style.txt",
            "hold-shortcut.txt",
            "dictation-mode.txt",
            "phrase-start.txt",
            "shortcut-sounds.txt",
            "shortcut-source.txt",
            "indicator.txt",
        ] {
            if dir.join(file).try_exists()? {
                return Ok(dir.clone());
            }
        }
    }
    Ok(current)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn existing_profiles_are_never_combined_or_overwritten() -> Result<()> {
        let root = std::env::temp_dir().join(format!("stolas-profile-{}", std::process::id()));
        std::fs::create_dir(&root)?;
        let old = root.join("WindowTranscriber");
        let new = root.join("StolasCaptions");
        assert_eq!(select(&root)?, new);
        std::fs::create_dir(&old)?;
        std::fs::create_dir(&new)?;
        std::fs::write(old.join("personal-icon.bin"), b"legacy")?;
        assert_eq!(select(&root)?, new);
        std::fs::write(old.join("dictation-mode.txt"), b"Toggle")?;
        assert_eq!(select(&root)?, old);
        std::fs::write(new.join("hold-shortcut.txt"), b"F8")?;
        assert_eq!(select(&root)?, new);
        assert_eq!(std::fs::read(old.join("personal-icon.bin"))?, b"legacy");
        std::fs::remove_file(old.join("dictation-mode.txt"))?;
        for (dir, file) in [(old, "personal-icon.bin"), (new, "hold-shortcut.txt")] {
            std::fs::remove_file(dir.join(file))?;
            std::fs::remove_dir(dir)?;
        }
        std::fs::remove_dir(root)?;
        Ok(())
    }
}
