pub struct AppConfig {
    pub database_url: Option<String>,
}

pub fn load_config() -> AppConfig {
    let _ = dotenvy::dotenv();
    AppConfig { database_url: std::env::var("DATABASE_URL").ok() }
}
