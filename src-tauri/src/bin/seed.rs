use novapos_desktop_lib::auth::hash_password;
use sqlx::postgres::PgPoolOptions;

// Phase 2a manual verification needs at least one category + product to show
// up immediately after a fresh Tauri instance's first `pull_and_apply` --
// these are seeded straight into Postgres (never into any local SQLite file:
// the whole point of the direct-to-Postgres architecture is that a fresh
// client pulls its own local copy down on its own).
const SEED_CATEGORY_NAME: &str = "Beverages";
const SEED_PRODUCT_NAME: &str = "Cola 500ml";
const SEED_PRODUCT_SKU: &str = "BEV-COLA-500";
const SEED_PRODUCT_UNIT: &str = "pcs";
const SEED_PRODUCT_COST_PRICE_CENTS: i32 = 8_000; // Rs 80.00
const SEED_PRODUCT_RETAIL_PRICE_CENTS: i32 = 12_000; // Rs 120.00
const SEED_PRODUCT_WHOLESALE_PRICE_CENTS: i32 = 10_000; // Rs 100.00
const SEED_PRODUCT_STOCK_QTY: f64 = 50.0;
const SEED_PRODUCT_LOW_STOCK_THRESHOLD: f64 = 10.0;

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

    // categories.name has no unique constraint (see
    // src-tauri/migrations/postgres/0001_init.sql), so a plain
    // `ON CONFLICT DO NOTHING` has no conflict target to catch a re-run --
    // `WHERE NOT EXISTS` is what makes this idempotent instead.
    sqlx::query(
        "INSERT INTO categories (name, sort_order, active)
         SELECT $1, 0, true
         WHERE NOT EXISTS (SELECT 1 FROM categories WHERE name = $1)",
    )
    .bind(SEED_CATEGORY_NAME)
    .execute(&pool)
    .await
    .expect("insert seed category");

    let (category_id,): (String,) = sqlx::query_as("SELECT id::text FROM categories WHERE name = $1")
        .bind(SEED_CATEGORY_NAME)
        .fetch_one(&pool)
        .await
        .expect("fetch seed category id");

    // products.sku IS unique, so ON CONFLICT (sku) DO NOTHING is enough here,
    // matching the users.email pattern above.
    sqlx::query(
        "INSERT INTO products (name, sku, category_id, unit, cost_price_cents, retail_price_cents,
                                wholesale_price_cents, stock_qty, low_stock_threshold, active)
         VALUES ($1, $2, $3::uuid, $4, $5, $6, $7, $8, $9, true)
         ON CONFLICT (sku) DO NOTHING",
    )
    .bind(SEED_PRODUCT_NAME)
    .bind(SEED_PRODUCT_SKU)
    .bind(&category_id)
    .bind(SEED_PRODUCT_UNIT)
    .bind(SEED_PRODUCT_COST_PRICE_CENTS)
    .bind(SEED_PRODUCT_RETAIL_PRICE_CENTS)
    .bind(SEED_PRODUCT_WHOLESALE_PRICE_CENTS)
    .bind(SEED_PRODUCT_STOCK_QTY)
    .bind(SEED_PRODUCT_LOW_STOCK_THRESHOLD)
    .execute(&pool)
    .await
    .expect("insert seed product");

    println!("Seeded admin@novapos.test (see docs/plan for the dev password)");
    println!("Seeded category {SEED_CATEGORY_NAME:?} and product {SEED_PRODUCT_NAME:?} ({SEED_PRODUCT_SKU})");
}
