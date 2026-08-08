use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};

// Takes a plain `&Path` rather than an `AppHandle` so it's testable with
// `tempfile::tempdir()`, matching backup.rs's established do_*-function /
// #[tauri::command]-wrapper split.
//
// If `filename` already exists in `dir`, appends " (1)", " (2)", etc.
// before the extension until an unused name is found -- matches Windows'
// own familiar duplicate-file convention, so a re-downloaded invoice never
// silently overwrites or fails.
pub(crate) fn do_save_bytes_to_downloads(dir: &Path, bytes: &[u8], filename: &str) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;

    let path = Path::new(filename);
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("file");
    let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("pdf");

    let mut candidate = dir.join(filename);
    let mut n = 1;
    while candidate.exists() {
        candidate = dir.join(format!("{stem} ({n}).{ext}"));
        n += 1;
    }

    std::fs::write(&candidate, bytes)?;
    Ok(candidate)
}

// Resolves the OS Downloads folder via Tauri's core path resolver
// (app_handle.path().download_dir()) -- this is core Tauri API, not a
// plugin, the same family as the app_data_dir()/current_exe() calls
// already used elsewhere in this codebase (db.rs, backup.rs).
//
// No require_admin/session gating: every user can already download their
// own invoices via the existing (broken) path -- this preserves that.
#[tauri::command]
pub fn save_bytes_to_downloads(app_handle: AppHandle, bytes: Vec<u8>, filename: String) -> Result<String, String> {
    let dir = app_handle.path().download_dir().map_err(|e| e.to_string())?;
    let path = do_save_bytes_to_downloads(&dir, &bytes, &filename).map_err(|e| e.to_string())?;
    Ok(path.display().to_string())
}

#[cfg(test)]
#[path = "files_test.rs"]
mod tests;
