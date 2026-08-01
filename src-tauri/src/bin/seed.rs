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

// Phase 2b manual verification needs at least one customer to show up
// immediately after a fresh Tauri instance's first `pull_and_apply`, same
// rationale as the category/product seeds above. A nonzero starting balance
// (rather than 0) means the Customers list's "dues" filter and the detail
// view's Statement tab both have something to show before any payment is
// ever received, and it gives the manual "Receive payment" walkthrough a
// real outstanding balance to pay down instead of creating one from scratch.
const SEED_CUSTOMER_NAME: &str = "Ahmed Traders";
const SEED_CUSTOMER_PHONE: &str = "+92-300-1234567";
const SEED_CUSTOMER_TYPE: &str = "retail";
const SEED_CUSTOMER_BALANCE_CENTS: i32 = 5_000; // Rs 50.00 outstanding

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

    // customers.name has no unique constraint either (see
    // src-tauri/migrations/postgres/0006_customers.sql), so this uses the
    // same `WHERE NOT EXISTS` idempotency pattern as the category seed above.
    sqlx::query(
        "INSERT INTO customers (name, phone, type, balance_cents, active)
         SELECT $1, $2, $3, $4, true
         WHERE NOT EXISTS (SELECT 1 FROM customers WHERE name = $1)",
    )
    .bind(SEED_CUSTOMER_NAME)
    .bind(SEED_CUSTOMER_PHONE)
    .bind(SEED_CUSTOMER_TYPE)
    .bind(SEED_CUSTOMER_BALANCE_CENTS)
    .execute(&pool)
    .await
    .expect("insert seed customer");

    println!("Seeded admin@novapos.test (see docs/plan for the dev password)");
    println!("Seeded category {SEED_CATEGORY_NAME:?} and product {SEED_PRODUCT_NAME:?} ({SEED_PRODUCT_SKU})");
    println!("Seeded customer {SEED_CUSTOMER_NAME:?} with balance {SEED_CUSTOMER_BALANCE_CENTS} cents");

    // Deliberately NOT seeding a `devices` row here: an earlier version of
    // this block inserted device code 'A' directly into Postgres, with a
    // comment claiming it was needed so PosPage's invoice numbering wouldn't
    // fall back to "X" on a fresh seed. That's not what nextInvoiceNo()
    // actually reads -- it falls back to "X" only when
    // localStorage.getItem("novapos.deviceCode") is unset, and that's set by
    // devicesRepo.getDeviceCode() at login (via the claim_device_code
    // command), never by this seed script, which never touches local
    // SQLite or localStorage. The block's only real effect was to burn
    // letter "A" from do_claim_device_code's shared 26-letter pool (see
    // src-tauri/src/commands/devices.rs), so the first real device to log
    // in would get "B" instead of "A" -- no benefit, just a confusing
    // surprise for anyone inspecting the devices table after a fresh seed.
    // A real device claims its own code the first time a user logs in.
}
