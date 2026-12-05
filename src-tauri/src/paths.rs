use std::path::PathBuf;

use crate::error::ApiError;

pub fn exe(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

pub fn root() -> Result<PathBuf, ApiError> {
    let dir = dirs::data_dir()
        .ok_or_else(|| ApiError::msg("Could not find an app data folder."))?
        .join("get");
    std::fs::create_dir_all(dir.join("bin"))?;
    std::fs::create_dir_all(dir.join("tmp"))?;
    Ok(dir)
}

pub fn bin_dir() -> Result<PathBuf, ApiError> {
    Ok(root()?.join("bin"))
}

pub fn tmp_dir() -> Result<PathBuf, ApiError> {
    Ok(root()?.join("tmp"))
}

pub fn settings_path() -> Result<PathBuf, ApiError> {
    Ok(root()?.join("settings.json"))
}

pub fn tool_path(name: &str) -> Result<PathBuf, ApiError> {
    Ok(bin_dir()?.join(exe(name)))
}

pub fn default_save_dir() -> PathBuf {
    dirs::download_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("."))
}
