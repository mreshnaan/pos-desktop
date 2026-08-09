use super::epoch_utc;
use chrono::{DateTime, Utc};
use sqlx::{PgPool, SqlitePool};

// pub(super) (not private) because pull_and_apply_recovers_from_a_malformed_stored_cursor_instead_of_failing_forever
// in the sibling categories_test.rs module needs to reference it directly.
pub(super) const SYNC_CURSOR_KEY: &str = "categories_last_pulled_at";

// CRITICAL FIX 1 (defense in depth): a missing/malformed field must fail the
// push loudly -- leaving the entry in the outbox for retry (do_drain_and_push's
// existing behavior on any error) -- rather than silently defaulting to "" / 0
// and overwriting the shared Postgres row with corrupted data.
pub(super) async fn push_category_upsert(remote: &PgPool, entity_id: &str, payload: &serde_json::Value) -> Result<(), String> {
    let name = payload["name"].as_str().ok_or_else(|| "outbox payload missing name".to_string())?;
    let sort_order = payload["sortOrder"].as_i64().ok_or_else(|| "outbox payload missing sortOrder".to_string())?;
    let active = payload["active"].as_bool().ok_or_else(|| "outbox payload missing active".to_string())?;
    let updated_at = payload["updatedAt"].as_str().ok_or_else(|| "outbox payload missing updatedAt".to_string())?;
    // Optional, not ok_or_else like the fields above: an outbox entry
    // queued before this branch added parentId legitimately lacks the key.
    let parent_id = payload.get("parentId").and_then(|v| v.as_str());

    sqlx::query(
        "INSERT INTO categories (id, name, sort_order, active, updated_at, parent_id) VALUES ($1::uuid, $2, $3, $4, $5::timestamptz, $6::uuid)
         ON CONFLICT (id) DO UPDATE SET name = excluded.name, sort_order = excluded.sort_order,
           active = excluded.active, updated_at = excluded.updated_at, parent_id = excluded.parent_id",
    )
    .bind(entity_id)
    .bind(name)
    .bind(sort_order as i32)
    .bind(active)
    .bind(updated_at)
    .bind(parent_id)
    .execute(remote)
    .await
    .map_err(|e| e.to_string())?;
    Ok(())
}

// Pulls categories changed since the local cursor and upserts them locally
// (last-write-wins by updated_at), then advances the cursor.
//
// CRITICAL FIX 2: last-write-wins used to compare `updated_at::text` (Postgres's
// own text rendering, e.g. "2026-07-30 12:53:59.229378+00") against the
// locally-stored RFC3339 string (e.g. "2026-07-30T12:53:58.207273500+00:00")
// as plain STRINGS in the SQLite upsert's WHERE guard. Because these are two
// different lexical formats (space vs 'T', no colon in the offset), that
// comparison was not equivalent to a real timestamp comparison -- a remote
// update on the same calendar date could never win, and since `applied` was
// incremented and the cursor advanced regardless, a dropped update was lost
// permanently, not retried. This version parses both sides into real
// `chrono::DateTime<Utc>` values and compares those in Rust instead.
pub(super) async fn pull_categories(local: &SqlitePool, remote: &PgPool) -> Result<usize, String> {
    let cursor: Option<(String,)> = sqlx::query_as("SELECT value FROM sync_state WHERE key = ?")
        .bind(SYNC_CURSOR_KEY)
        .fetch_optional(local)
        .await
        .map_err(|e| e.to_string())?;
    // A cursor that fails to parse (e.g. one written by an older app version
    // in a different timestamp format -- this exact scenario was reproduced
    // during this pass: an earlier build stored Postgres's own text-rendered
    // "2026-07-30 12:26:31.828006+00" instead of RFC3339) must not hard-fail
    // sync forever. Fall back to a full resync from the epoch instead --
    // consistent with this whole fix pass's theme of failing loudly for NEW
    // corruption but recovering gracefully from already-stale stored state.
    let since: DateTime<Utc> = match cursor {
        Some((v,)) => DateTime::parse_from_rfc3339(&v).map(|dt| dt.with_timezone(&Utc)).unwrap_or_else(|e| {
            eprintln!("pull_and_apply: stored sync cursor {v:?} failed to parse ({e}), falling back to a full resync");
            epoch_utc()
        }),
        None => epoch_utc(),
    };

    let rows: Vec<(String, String, i32, bool, DateTime<Utc>, Option<String>)> = sqlx::query_as(
        "SELECT id::text, name, sort_order, active, updated_at, parent_id::text FROM categories WHERE updated_at > $1 ORDER BY updated_at",
    )
    .bind(since)
    .fetch_all(remote)
    .await
    .map_err(|e| e.to_string())?;

    // A row is only guaranteed to sort after its parent by `updated_at` if
    // nothing ever touches the parent again. The active-children guard on
    // deactivation forces children to be removed first, so a parent's own
    // deactivation lands LATER than its child's -- the child can then be
    // inserted here before its parent exists locally, tripping the FK. Defer
    // FK checking to COMMIT so insertion order within this transaction
    // doesn't matter, while a genuinely missing parent still fails the pull.
    let mut tx = local.begin().await.map_err(|e| e.to_string())?;
    sqlx::query("PRAGMA defer_foreign_keys = ON").execute(&mut *tx).await.map_err(|e| e.to_string())?;

    let mut applied = 0usize;
    // Tracks "how far into Postgres's history have we looked" -- advances for
    // every row considered, independent of whether it actually won locally,
    // so a locally-superseding remote row is still marked as seen and isn't
    // re-pulled forever.
    let mut latest = since;
    for (id, name, sort_order, active, updated_at, parent_id) in &rows {
        if *updated_at > latest {
            latest = *updated_at;
        }

        let existing: Option<(String,)> = sqlx::query_as("SELECT updated_at FROM categories WHERE id = ?")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| e.to_string())?;

        // A local row whose stored updated_at fails to parse (e.g. one
        // written by the pre-Critical-Fix-2 code, which round-tripped
        // Postgres's own text format instead of RFC3339 on every fresh
        // insert from a pull -- not just on the cursor, which was the first
        // instance of this bug class found and fixed) must not hard-fail
        // sync forever, the same way an unparseable cursor mustn't. Treat it
        // as infinitely old so the remote row always wins and rewrites it in
        // RFC3339, self-healing the poisoned row on the very next sync.
        let is_newer = match existing {
            None => true,
            Some((existing_str,)) => match DateTime::parse_from_rfc3339(&existing_str) {
                Ok(dt) => *updated_at > dt.with_timezone(&Utc),
                Err(e) => {
                    eprintln!(
                        "pull_and_apply: local row {id} has unparseable updated_at {existing_str:?} ({e}), letting the remote row win to self-heal"
                    );
                    true
                }
            },
        };
        if !is_newer {
            continue;
        }

        sqlx::query(
            "INSERT INTO categories (id, name, sort_order, active, updated_at, parent_id) VALUES (?, ?, ?, ?, ?, ?)
             ON CONFLICT(id) DO UPDATE SET name = excluded.name, sort_order = excluded.sort_order,
               active = excluded.active, updated_at = excluded.updated_at, parent_id = excluded.parent_id",
        )
        .bind(id)
        .bind(name)
        .bind(*sort_order as i64)
        .bind(*active)
        .bind(updated_at.to_rfc3339())
        .bind(parent_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;

        // Only rows that were ACTUALLY written locally (i.e. were newer)
        // count as applied -- not every row considered.
        applied += 1;
    }

    sqlx::query("INSERT INTO sync_state (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value")
        .bind(SYNC_CURSOR_KEY)
        .bind(latest.to_rfc3339())
        .execute(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;

    tx.commit().await.map_err(|e| e.to_string())?;

    Ok(applied)
}
