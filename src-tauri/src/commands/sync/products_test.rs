#![cfg(test)]

use super::products::*;
use super::test_support::*;
use super::{do_drain_and_push, do_pull_and_apply, enqueue_outbox_tx};

// The direct proof that delta-based stock sync is actually safe under
// concurrency, not just an assertion that the code compiles -- two
// independent local outboxes (simulating two devices) each push their own
// stock delta for the SAME remote product, and both must land, regardless
// of push order. See the Phase 2a design spec §4/§7.
#[tokio::test]
async fn two_devices_pushing_stock_deltas_for_the_same_product_both_land() {
    let _guard = categories_test_lock().lock().await;
    let remote = test_remote_pool().await;
    cleanup_products(&remote).await;

    let category_id: (String,) = sqlx::query_as(
        "INSERT INTO categories (name, sort_order, active) VALUES ('Test Category For Stock Sync', 1, true) RETURNING id::text",
    )
    .fetch_one(&remote)
    .await
    .unwrap();

    let product_id: (String,) = sqlx::query_as(
        "INSERT INTO products (name, sku, category_id, unit, cost_price_cents, retail_price_cents,
                                wholesale_price_cents, stock_qty, low_stock_threshold, active)
         VALUES ('Shared Product', 'SKU-SHARED', $1::uuid, 'pcs', 100, 200, 150, 10, 5, true)
         RETURNING id::text",
    )
    .bind(&category_id.0)
    .fetch_one(&remote)
    .await
    .unwrap();
    let product_id = product_id.0;

    // push_stock_delta now requires a real, matching stock_movements row
    // (movementId) to mark as applied -- see final-review IMPORTANT FIX
    // 7 -- so each device needs its OWN movement row inserted remotely
    // first, matching what do_adjust_stock would really produce.
    let user_id = insert_test_user(&remote, "stock-sync-test-a@example.com").await;

    let movement_a: (String,) = sqlx::query_as(
        "INSERT INTO stock_movements (product_id, kind, qty_delta, note, date, by)
         VALUES ($1::uuid, 'adjustment', -3, 'Device A', now(), $2::uuid) RETURNING id::text",
    )
    .bind(&product_id)
    .bind(&user_id)
    .fetch_one(&remote)
    .await
    .unwrap();

    let movement_b: (String,) = sqlx::query_as(
        "INSERT INTO stock_movements (product_id, kind, qty_delta, note, date, by)
         VALUES ($1::uuid, 'adjustment', -5, 'Device B', now(), $2::uuid) RETURNING id::text",
    )
    .bind(&product_id)
    .bind(&user_id)
    .fetch_one(&remote)
    .await
    .unwrap();

    let device_a = crate::db::test_helpers::setup_test_db().await;
    let mut tx_a = device_a.begin().await.unwrap();
    enqueue_outbox_tx(
        &mut tx_a, "products", "stock_delta", &product_id,
        &serde_json::json!({ "productId": product_id, "delta": -3, "movementId": movement_a.0 }),
    ).await.unwrap();
    tx_a.commit().await.unwrap();

    let device_b = crate::db::test_helpers::setup_test_db().await;
    let mut tx_b = device_b.begin().await.unwrap();
    enqueue_outbox_tx(
        &mut tx_b, "products", "stock_delta", &product_id,
        &serde_json::json!({ "productId": product_id, "delta": -5, "movementId": movement_b.0 }),
    ).await.unwrap();
    tx_b.commit().await.unwrap();

    // Push B first, then A -- order must not matter.
    do_drain_and_push(&device_b, &remote).await.unwrap();
    do_drain_and_push(&device_a, &remote).await.unwrap();

    let (final_stock,): (f64,) = sqlx::query_as("SELECT stock_qty FROM products WHERE id = $1::uuid")
        .bind(&product_id)
        .fetch_one(&remote)
        .await
        .unwrap();
    assert_eq!(final_stock, 2.0, "10 - 3 - 5 = 2, regardless of which device's push landed first");

    // cleanup_products (deletes stock_movements then products) MUST run
    // before deleting the category: products.category_id REFERENCES
    // categories(id) with no ON DELETE CASCADE, so deleting the category
    // first would violate that FK while the product still exists.
    cleanup_products(&remote).await;
    sqlx::query("DELETE FROM categories WHERE id = $1::uuid").bind(&category_id.0).execute(&remote).await.unwrap();
    cleanup_user(&remote, &user_id).await;
}

// Regression test for final-review IMPORTANT FIX 7: if the app crashes
// (or the local `DELETE FROM outbox` fails) after a stock_delta's remote
// increment has already committed but before the local outbox row is
// deleted, the next sync retry used to re-apply the SAME delta again,
// silently corrupting the stock total. This simulates exactly that
// scenario -- "the local outbox entry was never deleted" -- by invoking
// push_stock_delta directly twice with the same payload, and asserts the
// delta is reflected exactly once.
#[tokio::test]
async fn push_stock_delta_is_idempotent_under_outbox_redelivery() {
    let _guard = categories_test_lock().lock().await;
    let remote = test_remote_pool().await;
    cleanup_products(&remote).await;

    let category_id: (String,) = sqlx::query_as(
        "INSERT INTO categories (name, sort_order, active) VALUES ('Idempotency Test Category', 1, true) RETURNING id::text",
    )
    .fetch_one(&remote)
    .await
    .unwrap();

    let product_id: (String,) = sqlx::query_as(
        "INSERT INTO products (name, sku, category_id, unit, cost_price_cents, retail_price_cents,
                                wholesale_price_cents, stock_qty, low_stock_threshold, active)
         VALUES ('Idempotency Product', 'SKU-IDEMPOTENT', $1::uuid, 'pcs', 100, 200, 150, 10, 5, true)
         RETURNING id::text",
    )
    .bind(&category_id.0)
    .fetch_one(&remote)
    .await
    .unwrap();
    let product_id = product_id.0;

    let user_id = insert_test_user(&remote, "stock-sync-idempotency-test@example.com").await;

    let movement_id: (String,) = sqlx::query_as(
        "INSERT INTO stock_movements (product_id, kind, qty_delta, note, date, by)
         VALUES ($1::uuid, 'adjustment', 5, 'Idempotency test', now(), $2::uuid) RETURNING id::text",
    )
    .bind(&product_id)
    .bind(&user_id)
    .fetch_one(&remote)
    .await
    .unwrap();

    let payload = serde_json::json!({ "productId": product_id, "delta": 5, "movementId": movement_id.0 });

    // Re-deliver the SAME payload twice, exactly as a crash-then-retry
    // would, without deleting anything in between.
    push_stock_delta(&remote, &payload).await.unwrap();
    push_stock_delta(&remote, &payload).await.unwrap();

    let (final_stock,): (f64,) = sqlx::query_as("SELECT stock_qty FROM products WHERE id = $1::uuid")
        .bind(&product_id)
        .fetch_one(&remote)
        .await
        .unwrap();
    assert_eq!(final_stock, 15.0, "10 + 5 applied exactly ONCE despite the delta being pushed twice");

    let (applied,): (bool,) = sqlx::query_as("SELECT applied_to_stock FROM stock_movements WHERE id = $1::uuid")
        .bind(&movement_id.0)
        .fetch_one(&remote)
        .await
        .unwrap();
    assert!(applied, "the movement must be marked applied_to_stock after its first successful push");

    cleanup_products(&remote).await;
    sqlx::query("DELETE FROM categories WHERE id = $1::uuid").bind(&category_id.0).execute(&remote).await.unwrap();
    cleanup_user(&remote, &user_id).await;
}

// Regression test for re-review finding I1: any stock_delta outbox row
// enqueued by code that predates this idempotency mechanism only ever
// carried {productId, delta} -- no movementId at all -- and
// do_drain_and_push stops at the first failure by design, so a single
// pending legacy entry would wedge the ENTIRE outbox forever if
// push_stock_delta simply hard-required movementId. This asserts a
// payload missing movementId does NOT error, and instead falls back to
// the old plain (non-idempotent) increment for that one entry.
#[tokio::test]
async fn push_stock_delta_falls_back_for_a_legacy_payload_missing_movement_id() {
    let _guard = categories_test_lock().lock().await;
    let remote = test_remote_pool().await;
    cleanup_products(&remote).await;

    let category_id: (String,) = sqlx::query_as(
        "INSERT INTO categories (name, sort_order, active) VALUES ('I1 Legacy Payload Test Category', 1, true) RETURNING id::text",
    )
    .fetch_one(&remote)
    .await
    .unwrap();

    let product_id: (String,) = sqlx::query_as(
        "INSERT INTO products (name, sku, category_id, unit, cost_price_cents, retail_price_cents,
                                wholesale_price_cents, stock_qty, low_stock_threshold, active)
         VALUES ('Legacy Payload Product', 'SKU-LEGACY', $1::uuid, 'pcs', 100, 200, 150, 10, 5, true)
         RETURNING id::text",
    )
    .bind(&category_id.0)
    .fetch_one(&remote)
    .await
    .unwrap();
    let product_id = product_id.0;

    // Exactly the shape the OLD (pre-idempotency-fix) do_adjust_stock
    // enqueued -- no movementId field at all.
    let legacy_payload = serde_json::json!({ "productId": product_id, "delta": 4 });

    let result = push_stock_delta(&remote, &legacy_payload).await;

    assert!(result.is_ok(), "a legacy payload missing movementId must not hard-fail, got: {result:?}");

    let (final_stock,): (f64,) = sqlx::query_as("SELECT stock_qty FROM products WHERE id = $1::uuid")
        .bind(&product_id)
        .fetch_one(&remote)
        .await
        .unwrap();
    assert_eq!(final_stock, 14.0, "10 + 4 applied via the old non-idempotent fallback path");

    cleanup_products(&remote).await;
    sqlx::query("DELETE FROM categories WHERE id = $1::uuid").bind(&category_id.0).execute(&remote).await.unwrap();
}

// Regression test for re-review finding I2: the idempotency CTE's
// `marked` subquery is a data-modifying WITH clause, which Postgres
// always executes exactly once regardless of whether the primary query's
// WHERE clause ends up using its result. Before this fix, if the outer
// products UPDATE matched zero rows, the movement was still marked
// applied_to_stock = true, silently and permanently losing that delta
// with no error and no possible retry (the marker would suppress every
// future attempt too). This asserts push_stock_delta now returns an Err
// in that case -- loud failure instead of silent loss -- and that
// applied_to_stock IS still flipped to true even on this error path,
// exactly as the error message says ("investigate before this movement's
// marker suppresses any retry", not a claim of automatic recovery).
//
// The movement row must reference a REAL product to satisfy
// stock_movements.product_id's own FK (and Postgres's NO ACTION default
// means an existing product referenced by a movement can't just be
// hard-deleted afterward either) -- so "the outer UPDATE naturally
// matches zero rows" is constructed here by pushing a delta payload whose
// productId deliberately does NOT match the movement's real product,
// naming a product id that was never created at all.
#[tokio::test]
async fn push_stock_delta_errors_loudly_when_the_product_row_is_not_found() {
    let _guard = categories_test_lock().lock().await;
    let remote = test_remote_pool().await;
    cleanup_products(&remote).await;

    let category_id: (String,) = sqlx::query_as(
        "INSERT INTO categories (name, sort_order, active) VALUES ('I2 Missing Product Test Category', 1, true) RETURNING id::text",
    )
    .fetch_one(&remote)
    .await
    .unwrap();

    let product_id: (String,) = sqlx::query_as(
        "INSERT INTO products (name, sku, category_id, unit, cost_price_cents, retail_price_cents,
                                wholesale_price_cents, stock_qty, low_stock_threshold, active)
         VALUES ('I2 Real Product', 'SKU-I2REAL', $1::uuid, 'pcs', 100, 200, 150, 10, 5, true)
         RETURNING id::text",
    )
    .bind(&category_id.0)
    .fetch_one(&remote)
    .await
    .unwrap();

    let user_id = insert_test_user(&remote, "stock-sync-i2-test@example.com").await;

    let movement_id: (String,) = sqlx::query_as(
        "INSERT INTO stock_movements (product_id, kind, qty_delta, note, date, by)
         VALUES ($1::uuid, 'adjustment', 5, 'I2 test', now(), $2::uuid) RETURNING id::text",
    )
    .bind(&product_id.0)
    .bind(&user_id)
    .fetch_one(&remote)
    .await
    .unwrap();

    let nonexistent_product_id = uuid::Uuid::new_v4().to_string();
    let payload = serde_json::json!({
        "productId": nonexistent_product_id, "delta": 5, "movementId": movement_id.0
    });

    let result = push_stock_delta(&remote, &payload).await;

    let err = result.expect_err(
        "a movement marked applied but whose product UPDATE affected zero rows must be a loud error, not a silent Ok",
    );
    assert!(err.contains(&movement_id.0), "error should name the movement id, got: {err}");

    let (applied,): (bool,) = sqlx::query_as("SELECT applied_to_stock FROM stock_movements WHERE id = $1::uuid")
        .bind(&movement_id.0)
        .fetch_one(&remote)
        .await
        .unwrap();
    assert!(
        applied,
        "the marker IS still flipped to true even on this error path -- that's exactly why the error \
         message says to investigate before the marker suppresses any retry, not a claim of automatic recovery"
    );

    cleanup_products(&remote).await;
    sqlx::query("DELETE FROM categories WHERE id = $1::uuid").bind(&category_id.0).execute(&remote).await.unwrap();
    cleanup_user(&remote, &user_id).await;
}

#[tokio::test]
async fn pull_and_apply_brings_a_remote_only_product_into_local_sqlite() {
    let _guard = categories_test_lock().lock().await;
    let local = crate::db::test_helpers::setup_test_db().await;
    let remote = test_remote_pool().await;
    cleanup_products(&remote).await;

    let category_id: (String,) = sqlx::query_as(
        "INSERT INTO categories (name, sort_order, active) VALUES ('Pull Test Category', 1, true) RETURNING id::text",
    )
    .fetch_one(&remote)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO products (name, sku, category_id, unit, cost_price_cents, retail_price_cents,
                                wholesale_price_cents, stock_qty, low_stock_threshold, active)
         VALUES ('Remote Only Product', 'SKU-REMOTE', $1::uuid, 'pcs', 100, 200, 150, 5, 1, true)",
    )
    .bind(&category_id.0)
    .execute(&remote)
    .await
    .unwrap();

    let applied = do_pull_and_apply(&local, &remote).await.unwrap();

    assert!(applied >= 1);
    let (name,): (String,) = sqlx::query_as("SELECT name FROM products WHERE name = 'Remote Only Product'")
        .fetch_one(&local)
        .await
        .unwrap();
    assert_eq!(name, "Remote Only Product");

    // Same ordering fix as the stock-delta test above: delete the
    // referencing product before the category it points at.
    cleanup_products(&remote).await;
    sqlx::query("DELETE FROM categories WHERE id = $1::uuid").bind(&category_id.0).execute(&remote).await.unwrap();
}

// Proves the fractional-stock migration's Rust plumbing (push_stock_delta's
// f64 bind into Postgres's now-`double precision` stock_qty, and
// pull_products's ProductPullRow decoding that same column back as f64)
// round-trips a genuinely fractional value with no precision loss across
// the real local Postgres -- not just within SQLite (see
// adjust_stock_round_trips_a_fractional_quantity_exactly in
// commands/products.rs for the pure-SQLite half of this proof). f64 and
// Postgres's double precision are both IEEE 754 double-precision, so a
// simple decimal test value like 2.5 round-trips exactly.
#[tokio::test]
async fn push_stock_delta_and_pull_products_round_trip_a_fractional_quantity_exactly() {
    let _guard = categories_test_lock().lock().await;
    let remote = test_remote_pool().await;
    cleanup_products(&remote).await;

    let category_id: (String,) = sqlx::query_as(
        "INSERT INTO categories (name, sort_order, active) VALUES ('Fractional Round Trip Test Category', 1, true) RETURNING id::text",
    )
    .fetch_one(&remote)
    .await
    .unwrap();

    // Opening stock of 10.25 (e.g. "10.25 kg"), so both the pushed delta
    // AND the resulting total are genuinely fractional.
    let product_id: (String,) = sqlx::query_as(
        "INSERT INTO products (name, sku, category_id, unit, cost_price_cents, retail_price_cents,
                                wholesale_price_cents, stock_qty, low_stock_threshold, active)
         VALUES ('Fractional Product', 'SKU-FRACTIONAL', $1::uuid, 'kg', 100, 200, 150, 10.25, 1.5, true)
         RETURNING id::text",
    )
    .bind(&category_id.0)
    .fetch_one(&remote)
    .await
    .unwrap();
    let product_id = product_id.0;

    let user_id = insert_test_user(&remote, "stock-sync-fractional-test@example.com").await;

    let movement_id: (String,) = sqlx::query_as(
        "INSERT INTO stock_movements (product_id, kind, qty_delta, note, date, by)
         VALUES ($1::uuid, 'adjustment', 2.5, 'Fractional restock', now(), $2::uuid) RETURNING id::text",
    )
    .bind(&product_id)
    .bind(&user_id)
    .fetch_one(&remote)
    .await
    .unwrap();

    let payload = serde_json::json!({ "productId": product_id, "delta": 2.5, "movementId": movement_id.0 });
    push_stock_delta(&remote, &payload).await.unwrap();

    let (remote_stock,): (f64,) = sqlx::query_as("SELECT stock_qty FROM products WHERE id = $1::uuid")
        .bind(&product_id)
        .fetch_one(&remote)
        .await
        .unwrap();
    assert_eq!(remote_stock, 12.75, "10.25 + 2.5 = 12.75 exactly in Postgres after push_stock_delta");

    // Now pull that same product down into a fresh local SQLite db and
    // confirm the fractional value survives pull_products's own
    // decode-as-f64 / bind-as-f64 round trip too.
    let local = crate::db::test_helpers::setup_test_db().await;
    let applied = do_pull_and_apply(&local, &remote).await.unwrap();
    assert!(applied >= 1);

    let (local_stock, local_threshold): (f64, f64) =
        sqlx::query_as("SELECT stock_qty, low_stock_threshold FROM products WHERE id = ?")
            .bind(&product_id)
            .fetch_one(&local)
            .await
            .unwrap();
    assert_eq!(local_stock, 12.75, "the fractional stock_qty must survive the Postgres -> SQLite pull exactly");
    assert_eq!(local_threshold, 1.5, "the fractional low_stock_threshold must survive the pull exactly");

    cleanup_products(&remote).await;
    sqlx::query("DELETE FROM categories WHERE id = $1::uuid").bind(&category_id.0).execute(&remote).await.unwrap();
    cleanup_user(&remote, &user_id).await;
}

#[tokio::test]
async fn postgres_stock_value_cents_rounds_half_away_from_zero_like_sqlite() {
    // stock_qty = 2.5, cost_price_cents = 101 -> stock_qty * cost_price_cents
    // = 252.5 exactly, landing precisely on a .5-cent rounding boundary.
    // Postgres's double-precision ROUND() uses round-half-to-even and would
    // produce 252 (the nearest even integer); the fix in
    // migrations/postgres/0005_stock_value_cents_rounding.sql casts through
    // `numeric` first, which rounds half-away-from-zero like SQLite's
    // ROUND() -- producing 253. This proves the two databases' independently
    // generated stock_value_cents columns agree on this boundary case.
    let _guard = categories_test_lock().lock().await;
    let remote = test_remote_pool().await;
    cleanup_products(&remote).await;

    let category_id: (String,) = sqlx::query_as(
        "INSERT INTO categories (name, sort_order, active) VALUES ('Rounding Boundary Test Category', 1, true) RETURNING id::text",
    )
    .fetch_one(&remote)
    .await
    .unwrap();

    let (stock_value_cents,): (i32,) = sqlx::query_as(
        "INSERT INTO products (name, sku, category_id, unit, cost_price_cents, retail_price_cents,
                                wholesale_price_cents, stock_qty, low_stock_threshold, active)
         VALUES ('Rounding Boundary Product', 'SKU-ROUNDING-BOUNDARY', $1::uuid, 'kg', 101, 200, 150, 2.5, 0, true)
         RETURNING stock_value_cents",
    )
    .bind(&category_id.0)
    .fetch_one(&remote)
    .await
    .unwrap();

    assert_eq!(
        stock_value_cents, 253,
        "252.5 cents must round half-away-from-zero to 253, matching SQLite, not half-to-even to 252"
    );

    cleanup_products(&remote).await;
    sqlx::query("DELETE FROM categories WHERE id = $1::uuid").bind(&category_id.0).execute(&remote).await.unwrap();
}
