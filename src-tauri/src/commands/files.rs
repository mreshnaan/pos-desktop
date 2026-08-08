use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};

// Plain &Path (not AppHandle) keeps this testable with tempfile::tempdir().
// Collisions get " (1)", " (2)", etc. before the extension -- never overwrite.
pub(crate) fn do_save_bytes_to_downloads(dir: &Path, bytes: &[u8], filename: &str) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;

    let safe_name = Path::new(filename)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("file.pdf");
    let name_path = Path::new(safe_name);
    let stem = name_path.file_stem().and_then(|s| s.to_str()).unwrap_or("file");
    let ext = name_path.extension().and_then(|s| s.to_str()).unwrap_or("pdf");

    let mut candidate = dir.join(safe_name);
    let mut n = 1;
    while candidate.exists() {
        candidate = dir.join(format!("{stem} ({n}).{ext}"));
        n += 1;
    }

    std::fs::write(&candidate, bytes)?;
    Ok(candidate)
}

// download_dir() is core Tauri API, not a plugin -- same family as the
// app_data_dir()/current_exe() calls already used in db.rs and backup.rs.
#[tauri::command]
pub fn save_bytes_to_downloads(app_handle: AppHandle, bytes: Vec<u8>, filename: String) -> Result<String, String> {
    let dir = app_handle.path().download_dir().map_err(|e| e.to_string())?;
    let path = do_save_bytes_to_downloads(&dir, &bytes, &filename).map_err(|e| e.to_string())?;
    Ok(path.display().to_string())
}

#[cfg(test)]
#[path = "files_test.rs"]
mod tests;
