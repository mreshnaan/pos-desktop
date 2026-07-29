pub struct AppConfig {
    pub database_url: String,
}

pub fn load_config() -> AppConfig {
    let _ = dotenvy::dotenv();
    let database_url = std::env::var("DATABASE_URL").expect("DATABASE_URL must be set (see src-tauri/.env.example)");
    AppConfig { database_url }
}
