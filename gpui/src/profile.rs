use anyhow::{Context, Result};
use std::path::PathBuf;

pub fn directory() -> Result<PathBuf> {
    Ok(
        PathBuf::from(std::env::var_os("LOCALAPPDATA").context("LocalAppData unavailable")?)
            .join("StolasCaptions-GPUI-preview"),
    )
}
