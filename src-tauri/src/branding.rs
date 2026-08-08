// Single source of truth for the app's identity on the backend -- the
// frontend has its own equivalent at src/config/branding.ts (a TypeScript
// file can't import this one, so the two are kept in sync by hand on a
// rename; see that file's own header comment).
//
// tauri.conf.json's `productName`/window `title` are the one place that
// still needs a second manual edit on a rename: Tauri requires them as
// static JSON, so they can't reference a Rust constant.

pub const APP_NAME: &str = "NovaPOS";
pub const APP_SHORT_NAME: &str = "novapos";
pub const DB_FILENAME: &str = "novapos.sqlite";
pub const DATA_DIR_NAME: &str = "data";
pub const BACKUP_DIR_NAME: &str = "backups";
