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
            // Historical profile marker only. Never open it or use its contents as artwork.
            "personal-icon.bin",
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
        let marker = "personal-icon.bin";
        std::fs::write(old.join(marker), b"not an image")?;
        assert_eq!(select(&root)?, old);
        std::fs::write(new.join(marker), b"also not an image")?;
        for binding in ["", "Ctrl+Space"] {
            std::fs::write(old.join("hold-shortcut.txt"), binding)?;
            std::fs::write(old.join("dictation-mode.txt"), "Toggle")?;
            assert_eq!(select(&root)?, new);
        }
        std::fs::remove_file(new.join(marker))?;
        assert_eq!(select(&root)?, old);
        std::fs::remove_file(old.join(marker))?;
        assert_eq!(select(&root)?, old);
        std::fs::remove_file(old.join("dictation-mode.txt"))?;
        std::fs::remove_file(old.join("hold-shortcut.txt"))?;
        assert_eq!(select(&root)?, new);
        std::fs::remove_dir(old)?;
        std::fs::remove_dir(new)?;
        std::fs::remove_dir(root)?;
        Ok(())
    }
}
