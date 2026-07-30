use novapos_desktop_lib::auth::hash_password;
use sqlx::postgres::PgPoolOptions;

#[tokio::main]
async fn main() {
    let _ = dotenvy::dotenv();
    let database_url = std::env::var("DATABASE_URL").expect("DATABASE_URL must be set");
    let pool = PgPoolOptions::new().max_connections(2).connect(&database_url).await.expect("connect to postgres");

    let admin_hash = hash_password("admin123").expect("hash admin password");
    sqlx::query(
        "INSERT INTO users (email, password_hash, name, role, active) VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT (email) DO NOTHING",
    )
    .bind("admin@novapos.test")
    .bind(&admin_hash)
    .bind("Admin")
    .bind("admin")
    .bind(true)
    .execute(&pool)
    .await
    .expect("insert seed admin user");

    println!("Seeded admin@novapos.test (see docs/plan for the dev password)");
}
