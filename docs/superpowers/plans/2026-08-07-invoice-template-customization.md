# Invoice Template Customization Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Let an admin customize the A4 PDF invoice (accent color, font, a 3rd "Formal" template, 4 show/hide field toggles) from Settings → Invoicing, with a live preview, while every default reproduces today's exact appearance.

**Architecture:** `InvoicingSettings` (already synced via the existing local-SQLite-first + outbox pattern) gains 6 new fields. The 3 pdfmake template functions (`classic.ts`, `modern.ts`, new `formal.ts`) call a shared `templates/shared.ts` helper layer for color/font/field-visibility, so that logic exists once. A live preview renders the form's in-progress (not-yet-saved) values against fixed sample data into a data-URL `<iframe>`.

**Tech Stack:** React/TypeScript + react-hook-form + Zod (frontend), Rust/Tauri + sqlx (backend), `pdfmake` for PDF generation.

## Global Constraints

- Every new `InvoicingSettings` field's default must reproduce today's exact invoice appearance — `accentColor: "#000000"`, `fontFamily: "sans"`, all four `show*` flags `true`. No existing installation's invoices may change look after this ships, until an admin deliberately changes a setting.
- Color/font/template customization applies to the **A4 PDF only**. The thermal receipt (`receipt.ts`) only gains the `showBusinessContact`/`showFooterNote` toggles — no color/font/template changes there.
- New settings sync exactly like the rest of `InvoicingSettings` already does: local SQLite first in a transaction, `enqueue_outbox_tx` in the same transaction, no new sync mechanism.
- `InvoicingTab.tsx`'s new controls follow this codebase's existing react-hook-form + `Controller` pattern (see the existing `taxEnabled` `Switch` wiring) — do not introduce a different form library or pattern.
- The new serif font file must be raw `.ttf`/`.otf` — pdfmake's font embedder does NOT accept `.woff`/`.woff2` (verified empirically during design: a `.woff2` throws `RangeError: Offset is outside the bounds of the DataView` inside pdfmake's embedder; `.woff` fails the same way). Use `@expo-google-fonts/pt-serif`'s raw `.ttf` files (SIL Open Font License 1.1 — freely bundleable, same license class as pdfmake's own bundled Roboto), not any `@fontsource`/`@openfonts` package (those ship woff/woff2 only).
- Design doc: `docs/superpowers/specs/2026-08-07-invoice-template-customization-design.md`.

---

### Task 1: Backend — extend `InvoicingSettings` schema, struct, and CRUD commands

**Files:**
- Create: `src-tauri/migrations/sqlite/0015_invoicing_customization.sql`
- Create: `src-tauri/migrations/postgres/0012_invoicing_customization.sql`
- Modify: `src-tauri/src/models.rs` (the `InvoicingSettings` struct, currently lines 223-229)
- Modify: `src-tauri/src/commands/settings.rs` (`do_get_invoicing_settings`, `do_save_invoicing_settings`, `save_invoicing_settings` command wrapper)
- Modify: `src-tauri/src/commands/settings_test.rs`
- Modify: `src-tauri/src/commands/sync/settings_test.rs` (one pre-existing call site only — see Step 6a; the rest of this file is Task 2's job)

**Interfaces:**
- Consumes: nothing new — extends the existing singleton-row pattern (`INVOICING_SETTINGS_ID = "invoicing"`).
- Produces: `InvoicingSettings` struct gains `accent_color: String`, `font_family: String`, `show_business_contact: bool`, `show_footer_note: bool`, `show_tax_breakdown: bool`, `show_cashier_name: bool`. `do_save_invoicing_settings` gains 6 new parameters in that same order, appended after the existing `currency: String` parameter. Task 2 (sync push/pull) and Task 3 (frontend schema) rely on these exact field names and order.

**Cross-file compile note:** `do_save_invoicing_settings`'s signature change breaks a pre-existing call site in `src-tauri/src/commands/sync/settings_test.rs:59` (`drain_and_push_sends_pending_invoicing_settings_to_postgres_and_clears_the_outbox`), which is a different file from the one this task otherwise touches. `cargo test --lib` always compiles the entire crate regardless of which test you filter for, so leaving that call site broken would make even this task's own Step 8 fail to compile, not just fail to pass. Step 6a below fixes only that one call site (matching this task's own new default values) — it does NOT rewrite the rest of that test file's push/pull logic for the new columns, which is Task 2's job.

- [ ] **Step 1: Write the failing test**

Add to `src-tauri/src/commands/settings_test.rs`, replacing the existing `save_invoicing_settings_round_trips_and_a_second_save_overwrites_in_place` test:

```rust
#[tokio::test]
async fn save_invoicing_settings_round_trips_and_a_second_save_overwrites_in_place() {
    let pool = setup_test_db().await;

    let saved = do_save_invoicing_settings(
        &pool,
        "classic".to_string(),
        "INV".to_string(),
        false,
        0.0,
        "LKR".to_string(),
        "#000000".to_string(),
        "sans".to_string(),
        true,
        true,
        true,
        true,
    )
    .await
    .unwrap();
    assert_eq!(saved.prefix, "INV");
    assert!(!saved.tax_enabled);
    assert_eq!(saved.accent_color, "#000000");
    assert_eq!(saved.font_family, "sans");
    assert!(saved.show_business_contact);
    assert!(saved.show_footer_note);
    assert!(saved.show_tax_breakdown);
    assert!(saved.show_cashier_name);

    let resaved = do_save_invoicing_settings(
        &pool,
        "formal".to_string(),
        "SHOP".to_string(),
        true,
        15.5,
        "LKR".to_string(),
        "#ff5500".to_string(),
        "serif".to_string(),
        false,
        false,
        false,
        false,
    )
    .await
    .unwrap();
    assert_eq!(resaved.template, "formal");
    assert_eq!(resaved.prefix, "SHOP");
    assert!(resaved.tax_enabled);
    assert_eq!(resaved.tax_rate_pct, 15.5);
    assert_eq!(resaved.accent_color, "#ff5500");
    assert_eq!(resaved.font_family, "serif");
    assert!(!resaved.show_business_contact);
    assert!(!resaved.show_footer_note);
    assert!(!resaved.show_tax_breakdown);
    assert!(!resaved.show_cashier_name);

    let (row_count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM invoicing_settings")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(row_count, 1);
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cd src-tauri && cargo test --lib save_invoicing_settings_round_trips`
Expected: FAIL to compile — `do_save_invoicing_settings` currently only takes 6 arguments, this test passes 12.

- [ ] **Step 3: Write the SQLite migration**

Create `src-tauri/migrations/sqlite/0015_invoicing_customization.sql`:

```sql
ALTER TABLE invoicing_settings ADD COLUMN accent_color text NOT NULL DEFAULT '#000000';
ALTER TABLE invoicing_settings ADD COLUMN font_family text NOT NULL DEFAULT 'sans';
ALTER TABLE invoicing_settings ADD COLUMN show_business_contact integer NOT NULL DEFAULT 1;
ALTER TABLE invoicing_settings ADD COLUMN show_footer_note integer NOT NULL DEFAULT 1;
ALTER TABLE invoicing_settings ADD COLUMN show_tax_breakdown integer NOT NULL DEFAULT 1;
ALTER TABLE invoicing_settings ADD COLUMN show_cashier_name integer NOT NULL DEFAULT 1;
```

- [ ] **Step 4: Write the Postgres migration**

Create `src-tauri/migrations/postgres/0012_invoicing_customization.sql`:

```sql
ALTER TABLE invoicing_settings ADD COLUMN accent_color text NOT NULL DEFAULT '#000000';
ALTER TABLE invoicing_settings ADD COLUMN font_family text NOT NULL DEFAULT 'sans' CHECK (font_family IN ('sans', 'serif'));
ALTER TABLE invoicing_settings ADD COLUMN show_business_contact boolean NOT NULL DEFAULT true;
ALTER TABLE invoicing_settings ADD COLUMN show_footer_note boolean NOT NULL DEFAULT true;
ALTER TABLE invoicing_settings ADD COLUMN show_tax_breakdown boolean NOT NULL DEFAULT true;
ALTER TABLE invoicing_settings ADD COLUMN show_cashier_name boolean NOT NULL DEFAULT true;
ALTER TABLE invoicing_settings DROP CONSTRAINT invoicing_settings_template_check;
ALTER TABLE invoicing_settings ADD CONSTRAINT invoicing_settings_template_check CHECK (template IN ('classic', 'modern', 'formal'));
```

(Constraint name `invoicing_settings_template_check` confirmed directly against the running dev database via `pg_constraint` during design — this is Postgres's standard auto-name for an inline column `CHECK`, not a guess.)

- [ ] **Step 5: Update the `InvoicingSettings` struct**

In `src-tauri/src/models.rs`, replace the existing `InvoicingSettings` struct (lines 223-229):

```rust
pub struct InvoicingSettings {
    pub template: String,
    pub prefix: String,
    pub tax_enabled: bool,
    pub tax_rate_pct: f64,
    pub currency: String,
    pub accent_color: String,
    pub font_family: String,
    pub show_business_contact: bool,
    pub show_footer_note: bool,
    pub show_tax_breakdown: bool,
    pub show_cashier_name: bool,
}
```

- [ ] **Step 6: Update `do_get_invoicing_settings` and `do_save_invoicing_settings`**

In `src-tauri/src/commands/settings.rs`, replace both functions:

```rust
pub(crate) async fn do_get_invoicing_settings(pool: &SqlitePool) -> Result<Option<InvoicingSettings>, String> {
    sqlx::query_as(
        "SELECT template, prefix, tax_enabled, tax_rate_pct, currency,
                accent_color, font_family, show_business_contact, show_footer_note,
                show_tax_breakdown, show_cashier_name
         FROM invoicing_settings WHERE id = ?",
    )
    .bind(INVOICING_SETTINGS_ID)
    .fetch_optional(pool)
    .await
    .map_err(|e| e.to_string())
}

pub(crate) async fn do_save_invoicing_settings(
    pool: &SqlitePool,
    template: String,
    prefix: String,
    tax_enabled: bool,
    tax_rate_pct: f64,
    currency: String,
    accent_color: String,
    font_family: String,
    show_business_contact: bool,
    show_footer_note: bool,
    show_tax_breakdown: bool,
    show_cashier_name: bool,
) -> Result<InvoicingSettings, String> {
    let updated_at = chrono::Utc::now().to_rfc3339();

    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
    sqlx::query(
        "INSERT INTO invoicing_settings
           (id, template, prefix, tax_enabled, tax_rate_pct, currency,
            accent_color, font_family, show_business_contact, show_footer_note,
            show_tax_breakdown, show_cashier_name, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT(id) DO UPDATE SET template = excluded.template, prefix = excluded.prefix,
           tax_enabled = excluded.tax_enabled, tax_rate_pct = excluded.tax_rate_pct,
           currency = excluded.currency, accent_color = excluded.accent_color,
           font_family = excluded.font_family, show_business_contact = excluded.show_business_contact,
           show_footer_note = excluded.show_footer_note, show_tax_breakdown = excluded.show_tax_breakdown,
           show_cashier_name = excluded.show_cashier_name, updated_at = excluded.updated_at",
    )
    .bind(INVOICING_SETTINGS_ID)
    .bind(&template)
    .bind(&prefix)
    .bind(tax_enabled)
    .bind(tax_rate_pct)
    .bind(&currency)
    .bind(&accent_color)
    .bind(&font_family)
    .bind(show_business_contact)
    .bind(show_footer_note)
    .bind(show_tax_breakdown)
    .bind(show_cashier_name)
    .bind(&updated_at)
    .execute(&mut *tx)
    .await
    .map_err(|e| e.to_string())?;

    let payload = json!({
        "template": template, "prefix": prefix, "taxEnabled": tax_enabled,
        "taxRatePct": tax_rate_pct, "currency": currency, "accentColor": accent_color,
        "fontFamily": font_family, "showBusinessContact": show_business_contact,
        "showFooterNote": show_footer_note, "showTaxBreakdown": show_tax_breakdown,
        "showCashierName": show_cashier_name, "updatedAt": updated_at,
    });
    enqueue_outbox_tx(&mut tx, "invoicing_settings", "upsert", INVOICING_SETTINGS_ID, &payload)
        .await
        .map_err(|e| e.to_string())?;
    tx.commit().await.map_err(|e| e.to_string())?;

    do_get_invoicing_settings(pool)
        .await?
        .ok_or_else(|| "invoicing settings vanished immediately after save".to_string())
}
```

- [ ] **Step 7: Update the `save_invoicing_settings` Tauri command wrapper**

In `src-tauri/src/commands/settings.rs`, replace:

```rust
#[tauri::command]
pub async fn save_invoicing_settings(
    pool: State<'_, SqlitePool>,
    session: State<'_, SessionState>,
    template: String,
    prefix: String,
    tax_enabled: bool,
    tax_rate_pct: f64,
    currency: String,
    accent_color: String,
    font_family: String,
    show_business_contact: bool,
    show_footer_note: bool,
    show_tax_breakdown: bool,
    show_cashier_name: bool,
) -> Result<InvoicingSettings, String> {
    require_admin(session.0.lock().unwrap().as_ref())?;
    do_save_invoicing_settings(
        pool.inner(), template, prefix, tax_enabled, tax_rate_pct, currency,
        accent_color, font_family, show_business_contact, show_footer_note,
        show_tax_breakdown, show_cashier_name,
    )
    .await
}
```

- [ ] **Step 8: Fix the one pre-existing call site this signature change breaks**

`src-tauri/src/commands/sync/settings_test.rs:59` calls `do_save_invoicing_settings` with the old 6-argument shape. Without fixing this, the whole crate fails to compile and Step 9 below cannot actually run. In `src-tauri/src/commands/sync/settings_test.rs`, replace only this call (inside `drain_and_push_sends_pending_invoicing_settings_to_postgres_and_clears_the_outbox`):

```rust
    crate::commands::settings::do_save_invoicing_settings(
        &local, "modern".to_string(), "SHOP".to_string(), true, 15.0, "LKR".to_string(),
        "#000000".to_string(), "sans".to_string(), true, true, true, true,
    )
    .await
    .unwrap();
```

Do not change anything else in this file — the rest of its push/pull assertions for the new columns are Task 2's job, not this one.

- [ ] **Step 9: Run the tests to verify they pass**

Run: `cd src-tauri && cargo test --lib invoicing_settings`
Expected: PASS (both `get_invoicing_settings_returns_none_when_never_saved` and `save_invoicing_settings_round_trips_and_a_second_save_overwrites_in_place` — this now compiles cleanly across the whole crate, including the fixed call site from Step 8)

- [ ] **Step 10: Commit**

```bash
git add src-tauri/migrations/sqlite/0015_invoicing_customization.sql src-tauri/migrations/postgres/0012_invoicing_customization.sql src-tauri/src/models.rs src-tauri/src/commands/settings.rs src-tauri/src/commands/settings_test.rs src-tauri/src/commands/sync/settings_test.rs
git commit -m "feat(desktop): extend InvoicingSettings with accent color, font, and field-visibility flags"
```

---

### Task 2: Backend — sync push/pull for the new fields

**Files:**
- Modify: `src-tauri/src/commands/sync/settings.rs` (`push_invoicing_settings_upsert`, `InvoicingSettingsPullRow`, `pull_invoicing_settings`)
- Modify: `src-tauri/src/commands/sync/settings_test.rs`

**Interfaces:**
- Consumes: the 6 new `InvoicingSettings` fields and their exact camelCase outbox payload keys from Task 1 (`accentColor`, `fontFamily`, `showBusinessContact`, `showFooterNote`, `showTaxBreakdown`, `showCashierName`).
- Produces: nothing new consumed by later tasks — this closes the sync loop for Task 1's fields.

- [ ] **Step 1: Write the failing test**

First read `src-tauri/src/commands/sync/settings_test.rs` to find the existing invoicing-settings push/pull test(s) and their exact helper functions (e.g. how a remote `invoicing_settings` row is seeded/cleaned up for a test — follow that same pattern). Add a test asserting the 6 new columns round-trip through `push_invoicing_settings_upsert`:

```rust
#[tokio::test]
async fn push_invoicing_settings_upsert_writes_the_new_style_fields() {
    let _guard = categories_test_lock().lock().await;
    let remote = test_remote_pool().await;
    cleanup_invoicing_settings(&remote).await;

    let payload = serde_json::json!({
        "template": "formal", "prefix": "INV", "taxEnabled": true, "taxRatePct": 10.0,
        "currency": "LKR", "accentColor": "#ff5500", "fontFamily": "serif",
        "showBusinessContact": false, "showFooterNote": false,
        "showTaxBreakdown": false, "showCashierName": false,
        "updatedAt": "2026-01-01T00:00:00Z",
    });

    push_invoicing_settings_upsert(&remote, "invoicing", &payload).await.unwrap();

    let (accent_color, font_family, show_business_contact, show_cashier_name): (String, String, bool, bool) =
        sqlx::query_as("SELECT accent_color, font_family, show_business_contact, show_cashier_name FROM invoicing_settings WHERE id = 'invoicing'")
            .fetch_one(&remote)
            .await
            .unwrap();
    assert_eq!(accent_color, "#ff5500");
    assert_eq!(font_family, "serif");
    assert!(!show_business_contact);
    assert!(!show_cashier_name);

    cleanup_invoicing_settings(&remote).await;
}
```

(If `cleanup_invoicing_settings`/`categories_test_lock`/`test_remote_pool` are named differently in the actual file, use the real names — read the file first rather than guessing.)

- [ ] **Step 2: Run test to verify it fails**

Run: `cd src-tauri && cargo test --lib push_invoicing_settings_upsert_writes_the_new_style_fields`
Expected: FAIL — `payload["accentColor"]` etc. are silently ignored by the current `push_invoicing_settings_upsert` (it only reads the 5 pre-existing keys), so the new columns keep their migration default rather than the test's values.

- [ ] **Step 3: Update `push_invoicing_settings_upsert`**

In `src-tauri/src/commands/sync/settings.rs`, replace the function (currently around line 36):

```rust
pub(super) async fn push_invoicing_settings_upsert(remote: &PgPool, entity_id: &str, payload: &serde_json::Value) -> Result<(), String> {
    let template = payload["template"].as_str().ok_or_else(|| "invoicing_settings payload missing template".to_string())?;
    let prefix = payload["prefix"].as_str().ok_or_else(|| "invoicing_settings payload missing prefix".to_string())?;
    let tax_enabled = payload["taxEnabled"].as_bool().ok_or_else(|| "invoicing_settings payload missing taxEnabled".to_string())?;
    let tax_rate_pct = payload["taxRatePct"].as_f64().ok_or_else(|| "invoicing_settings payload missing taxRatePct".to_string())?;
    let currency = payload["currency"].as_str().ok_or_else(|| "invoicing_settings payload missing currency".to_string())?;
    let accent_color = payload["accentColor"].as_str().ok_or_else(|| "invoicing_settings payload missing accentColor".to_string())?;
    let font_family = payload["fontFamily"].as_str().ok_or_else(|| "invoicing_settings payload missing fontFamily".to_string())?;
    let show_business_contact = payload["showBusinessContact"].as_bool().ok_or_else(|| "invoicing_settings payload missing showBusinessContact".to_string())?;
    let show_footer_note = payload["showFooterNote"].as_bool().ok_or_else(|| "invoicing_settings payload missing showFooterNote".to_string())?;
    let show_tax_breakdown = payload["showTaxBreakdown"].as_bool().ok_or_else(|| "invoicing_settings payload missing showTaxBreakdown".to_string())?;
    let show_cashier_name = payload["showCashierName"].as_bool().ok_or_else(|| "invoicing_settings payload missing showCashierName".to_string())?;
    let updated_at = payload["updatedAt"].as_str().ok_or_else(|| "invoicing_settings payload missing updatedAt".to_string())?;

    sqlx::query(
        "INSERT INTO invoicing_settings
           (id, template, prefix, tax_enabled, tax_rate_pct, currency,
            accent_color, font_family, show_business_contact, show_footer_note,
            show_tax_breakdown, show_cashier_name, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13::timestamptz)
         ON CONFLICT (id) DO UPDATE SET template = excluded.template, prefix = excluded.prefix,
           tax_enabled = excluded.tax_enabled, tax_rate_pct = excluded.tax_rate_pct,
           currency = excluded.currency, accent_color = excluded.accent_color,
           font_family = excluded.font_family, show_business_contact = excluded.show_business_contact,
           show_footer_note = excluded.show_footer_note, show_tax_breakdown = excluded.show_tax_breakdown,
           show_cashier_name = excluded.show_cashier_name, updated_at = excluded.updated_at",
    )
    .bind(entity_id)
    .bind(template)
    .bind(prefix)
    .bind(tax_enabled)
    .bind(tax_rate_pct)
    .bind(currency)
    .bind(accent_color)
    .bind(font_family)
    .bind(show_business_contact)
    .bind(show_footer_note)
    .bind(show_tax_breakdown)
    .bind(show_cashier_name)
    .bind(updated_at)
    .execute(remote)
    .await
    .map_err(|e| e.to_string())?;
    Ok(())
}
```

- [ ] **Step 4: Update `InvoicingSettingsPullRow` and `pull_invoicing_settings`**

In `src-tauri/src/commands/sync/settings.rs`, replace the struct (currently around line 155):

```rust
#[derive(Debug, sqlx::FromRow)]
struct InvoicingSettingsPullRow {
    template: String,
    prefix: String,
    tax_enabled: bool,
    tax_rate_pct: f64,
    currency: String,
    accent_color: String,
    font_family: String,
    show_business_contact: bool,
    show_footer_note: bool,
    show_tax_breakdown: bool,
    show_cashier_name: bool,
    updated_at: DateTime<Utc>,
}
```

In the same function, change the remote `SELECT`:

```rust
    let rows: Vec<InvoicingSettingsPullRow> = sqlx::query_as(
        "SELECT template, prefix, tax_enabled, tax_rate_pct, currency,
                accent_color, font_family, show_business_contact, show_footer_note,
                show_tax_breakdown, show_cashier_name, updated_at
         FROM invoicing_settings WHERE id = 'invoicing' AND updated_at > $1 ORDER BY updated_at",
    )
```

And the local `INSERT ... ON CONFLICT` in the same function:

```rust
        sqlx::query(
            "INSERT INTO invoicing_settings
               (id, template, prefix, tax_enabled, tax_rate_pct, currency,
                accent_color, font_family, show_business_contact, show_footer_note,
                show_tax_breakdown, show_cashier_name, updated_at)
             VALUES ('invoicing', ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(id) DO UPDATE SET template = excluded.template, prefix = excluded.prefix,
               tax_enabled = excluded.tax_enabled, tax_rate_pct = excluded.tax_rate_pct,
               currency = excluded.currency, accent_color = excluded.accent_color,
               font_family = excluded.font_family, show_business_contact = excluded.show_business_contact,
               show_footer_note = excluded.show_footer_note, show_tax_breakdown = excluded.show_tax_breakdown,
               show_cashier_name = excluded.show_cashier_name, updated_at = excluded.updated_at",
        )
        .bind(&row.template)
        .bind(&row.prefix)
        .bind(row.tax_enabled)
        .bind(row.tax_rate_pct)
        .bind(&row.currency)
        .bind(&row.accent_color)
        .bind(&row.font_family)
        .bind(row.show_business_contact)
        .bind(row.show_footer_note)
        .bind(row.show_tax_breakdown)
        .bind(row.show_cashier_name)
        .bind(row.updated_at.to_rfc3339())
```

(Read the existing function first to confirm this `INSERT`'s exact surrounding code — e.g. whether it's `.execute(local).await` immediately after, and preserve that tail unchanged, only inserting the new bind calls in the position matching the new column list above.)

- [ ] **Step 5: Run the tests to verify they pass**

Run: `cd src-tauri && cargo test --lib invoicing_settings -- --test-threads=1`
Expected: PASS (all push/pull invoicing_settings tests)

- [ ] **Step 6: Commit**

```bash
git add src-tauri/src/commands/sync/settings.rs src-tauri/src/commands/sync/settings_test.rs
git commit -m "feat(desktop): sync the new invoicing style fields to/from Postgres"
```

---

### Task 3: Frontend — schema, template signature, and shared style helpers

**Files:**
- Modify: `src/data/schemas.ts` (`invoicingSettingsSchema`, `DEFAULT_INVOICING`)
- Modify: `src/invoicing/templates/types.ts` (`InvoiceTemplate`)
- Create: `src/invoicing/templates/shared.ts`
- Create: `src/invoicing/templates/shared.test.ts`

**Interfaces:**
- Consumes: nothing new.
- Produces: `InvoicingSettings` type (Zod-inferred) gains the 6 fields exactly matching Task 1's camelCase payload keys. `InvoiceTemplate` type becomes `(sale: SaleDoc, business: BusinessSettings, invoicing: InvoicingSettings, cashierName: string | undefined) => TDocumentDefinitions` — Tasks 4, 5, 6, 7 all rely on this exact signature. `shared.ts` exports `pdfFontName`, `accentHeading`, `businessContactLines`, `footerNoteBlock`, `taxBreakdownRow`, `cashierLine` — Tasks 4 and 5 call these by these exact names.

- [ ] **Step 1: Update the Zod schema and default**

In `src/data/schemas.ts`, replace the existing `invoicingSettingsSchema` (currently lines 142-148):

```ts
export const invoicingSettingsSchema = z.object({
  template: z.enum(["classic", "modern", "formal"]),
  prefix: z.string().min(1).max(6),
  taxEnabled: z.boolean(),
  taxRatePct: z.number().min(0).max(100),
  currency: z.literal("LKR"),
  accentColor: z.string().regex(/^#[0-9a-fA-F]{6}$/),
  fontFamily: z.enum(["sans", "serif"]),
  showBusinessContact: z.boolean(),
  showFooterNote: z.boolean(),
  showTaxBreakdown: z.boolean(),
  showCashierName: z.boolean(),
});
```

Replace the existing `DEFAULT_INVOICING` (currently lines 173-179):

```ts
export const DEFAULT_INVOICING: InvoicingSettings = {
  template: "classic",
  prefix: "INV",
  taxEnabled: false,
  taxRatePct: 0,
  currency: "LKR",
  accentColor: "#000000",
  fontFamily: "sans",
  showBusinessContact: true,
  showFooterNote: true,
  showTaxBreakdown: true,
  showCashierName: true,
};
```

- [ ] **Step 2: Update the `InvoiceTemplate` type**

Replace `src/invoicing/templates/types.ts`:

```ts
import type { TDocumentDefinitions } from "pdfmake/interfaces";
import type { BusinessSettings, InvoicingSettings, SaleDoc } from "@/data/schemas";

export type InvoiceTemplate = (
  sale: SaleDoc,
  business: BusinessSettings,
  invoicing: InvoicingSettings,
  cashierName: string | undefined,
) => TDocumentDefinitions;
```

- [ ] **Step 3: Write the failing test for the shared helpers**

Create `src/invoicing/templates/shared.test.ts`:

```ts
import { describe, expect, it } from "vitest";
import {
  pdfFontName,
  accentHeading,
  businessContactLines,
  footerNoteBlock,
  taxBreakdownRow,
  cashierLine,
} from "./shared";
import type { BusinessSettings, SaleDoc } from "@/data/schemas";

const business: BusinessSettings = { name: "Nova Mart", address: "123 Main St", phone: "0771234567" };

const sale: SaleDoc = {
  invoiceNo: "INV-260720-A001",
  type: "retail",
  lines: [],
  subtotalCents: 100000,
  lineDiscountCents: 0,
  invoiceDiscountCents: 0,
  discountTotalCents: 0,
  taxRatePct: 10,
  taxCents: 10000,
  grandTotalCents: 110000,
  currency: "LKR",
  paidCents: 110000,
  balanceCents: 0,
  paymentMethod: "cash",
  status: "paid",
  cashierUid: "u",
  date: "2026-07-20T10:00:00.000Z",
};

describe("pdfFontName", () => {
  it("maps sans to Roboto and serif to Serif", () => {
    expect(pdfFontName("sans")).toBe("Roboto");
    expect(pdfFontName("serif")).toBe("Serif");
  });
});

describe("accentHeading", () => {
  it("includes the given color and font size", () => {
    const style = accentHeading("#ff5500", 20);
    expect(style.color).toBe("#ff5500");
    expect(style.fontSize).toBe(20);
  });
});

describe("businessContactLines", () => {
  it("returns address/phone lines when shown", () => {
    const lines = businessContactLines(business, true);
    expect(JSON.stringify(lines)).toContain("123 Main St");
    expect(JSON.stringify(lines)).toContain("0771234567");
  });
  it("returns an empty array when hidden", () => {
    expect(businessContactLines(business, false)).toEqual([]);
  });
});

describe("footerNoteBlock", () => {
  it("returns a text block with the footer note when shown", () => {
    const block = footerNoteBlock({ ...business, footerNote: "Custom note" }, true);
    expect(JSON.stringify(block)).toContain("Custom note");
  });
  it("returns an empty string when hidden", () => {
    expect(footerNoteBlock(business, false)).toBe("");
  });
});

describe("taxBreakdownRow", () => {
  it("returns a tax row when shown and tax is present", () => {
    const rows = taxBreakdownRow(sale, true);
    expect(rows.length).toBe(1);
  });
  it("returns an empty array when hidden even if tax is present", () => {
    expect(taxBreakdownRow(sale, false)).toEqual([]);
  });
  it("returns an empty array when shown but there's no tax", () => {
    expect(taxBreakdownRow({ ...sale, taxCents: 0 }, true)).toEqual([]);
  });
});

describe("cashierLine", () => {
  it("returns a line with the cashier name when shown and provided", () => {
    const line = cashierLine("Jane Cashier", true);
    expect(JSON.stringify(line)).toContain("Jane Cashier");
  });
  it("returns an empty array when hidden", () => {
    expect(cashierLine("Jane Cashier", false)).toEqual([]);
  });
  it("returns an empty array when shown but no name is available", () => {
    expect(cashierLine(undefined, true)).toEqual([]);
  });
});
```

- [ ] **Step 4: Run the test to verify it fails**

Run: `npx vitest run src/invoicing/templates/shared.test.ts`
Expected: FAIL — `Failed to resolve import "./shared"`

- [ ] **Step 5: Create `shared.ts`**

Create `src/invoicing/templates/shared.ts`:

```ts
import type { Style, Content, TableCell } from "pdfmake/interfaces";
import type { BusinessSettings, InvoicingSettings, SaleDoc } from "@/data/schemas";
import { formatMoney } from "@/domain/money";

export function pdfFontName(fontFamily: InvoicingSettings["fontFamily"]): string {
  return fontFamily === "serif" ? "Serif" : "Roboto";
}

export function accentHeading(color: string, fontSize: number): Style {
  return { fontSize, bold: true, color };
}

export function businessContactLines(business: BusinessSettings, show: boolean): Content[] {
  if (!show) return [];
  return [{ text: business.address ?? "" }, { text: business.phone ?? "" }];
}

// "" (not {}) for the hidden case -- pdfmake's Content union requires every
// object variant to carry its own discriminant field (e.g. ContentText's
// `text` is required, not optional), so a bare {} doesn't type-check. An
// empty string is a valid Content value and renders as nothing.
export function footerNoteBlock(business: BusinessSettings, show: boolean): Content {
  if (!show) return "";
  return {
    text: business.footerNote ?? "Thank you for your business!",
    margin: [0, 30, 0, 0],
    italics: true,
    alignment: "center" as const,
  };
}

export function taxBreakdownRow(sale: SaleDoc, show: boolean): TableCell[][] {
  if (!show || sale.taxCents <= 0) return [];
  return [
    [
      `Tax ${sale.taxRatePct ?? 0}%`,
      { text: formatMoney(sale.taxCents), alignment: "right" as const },
    ],
  ];
}

export function cashierLine(cashierName: string | undefined, show: boolean): Content[] {
  if (!show || !cashierName) return [];
  return [{ text: `Cashier: ${cashierName}` }];
}
```

- [ ] **Step 6: Run the test to verify it passes**

Run: `npx vitest run src/invoicing/templates/shared.test.ts`
Expected: PASS (11 tests)

- [ ] **Step 7: Commit**

```bash
git add src/data/schemas.ts src/invoicing/templates/types.ts src/invoicing/templates/shared.ts src/invoicing/templates/shared.test.ts
git commit -m "feat(desktop): extend InvoicingSettings schema and add shared PDF template style helpers"
```

---

### Task 4: Frontend — refactor Classic and Modern templates to use the shared helpers

**Files:**
- Modify: `src/invoicing/templates/classic.ts`
- Modify: `src/invoicing/templates/modern.ts`
- Modify: `src/invoicing/templates/templates.test.ts`

**Interfaces:**
- Consumes: `InvoiceTemplate` type and `shared.ts` helpers from Task 3.
- Produces: nothing new — both templates keep their existing exported names (`classic`, `modern`) and now correctly implement the extended `InvoiceTemplate` signature. Task 5's `formal.ts` and Task 7's call sites rely on the extended signature already being in place here.

- [ ] **Step 1: Update the failing test first**

Replace `src/invoicing/templates/templates.test.ts`:

```ts
import { describe, expect, it } from "vitest";
import { TEMPLATES } from "./index";
import type { SaleDoc, InvoicingSettings } from "@/data/schemas";
import { DEFAULT_INVOICING } from "@/data/schemas";

const sale: SaleDoc = {
  invoiceNo: "INV-260720-A001",
  type: "retail",
  lines: [
    {
      productId: "p",
      name: "Rice",
      qty: 2,
      unitPriceCents: 110000,
      unitCostCents: 90000,
      discount: null,
    },
  ],
  subtotalCents: 220000,
  lineDiscountCents: 0,
  invoiceDiscountCents: 0,
  discountTotalCents: 0,
  taxCents: 0,
  grandTotalCents: 220000,
  currency: "LKR",
  paidCents: 220000,
  balanceCents: 0,
  paymentMethod: "cash",
  status: "paid",
  cashierUid: "u",
  date: "2026-07-20T10:00:00.000Z",
};

describe("invoice templates", () => {
  for (const [name, tpl] of Object.entries(TEMPLATES)) {
    it(`${name} renders invoice number and totals`, () => {
      const def = JSON.stringify(tpl(sale, { name: "Nova Mart" }, DEFAULT_INVOICING, undefined));
      expect(def).toContain("INV-260720-A001");
      expect(def).toContain("Rs 2,200.00");
      expect(def).toContain("Nova Mart");
    });

    it(`${name} respects showBusinessContact = false`, () => {
      const business = { name: "Nova Mart", address: "Hidden Address", phone: "0000000000" };
      const invoicing: InvoicingSettings = { ...DEFAULT_INVOICING, showBusinessContact: false };
      const def = JSON.stringify(tpl(sale, business, invoicing, undefined));
      expect(def).not.toContain("Hidden Address");
      expect(def).not.toContain("0000000000");
    });

    it(`${name} respects showCashierName = true with a provided name`, () => {
      const invoicing: InvoicingSettings = { ...DEFAULT_INVOICING, showCashierName: true };
      const def = JSON.stringify(tpl(sale, { name: "Nova Mart" }, invoicing, "Jane Cashier"));
      expect(def).toContain("Jane Cashier");
    });

    it(`${name} uses the accent color`, () => {
      const invoicing: InvoicingSettings = { ...DEFAULT_INVOICING, accentColor: "#ff5500" };
      const def = JSON.stringify(tpl(sale, { name: "Nova Mart" }, invoicing, undefined));
      expect(def).toContain("#ff5500");
    });
  }
});
```

- [ ] **Step 2: Run the test to verify it fails**

Run: `npx vitest run src/invoicing/templates/templates.test.ts`
Expected: FAIL — `classic`/`modern` currently only accept 2 arguments; TypeScript will also flag the call sites as errors.

- [ ] **Step 3: Rewrite `classic.ts`**

Replace `src/invoicing/templates/classic.ts`:

```ts
import { formatMoney } from "@/domain/money";
import { lineTotal } from "@/domain/sale";
import type { InvoiceTemplate } from "./types";
import { accentHeading, businessContactLines, cashierLine, footerNoteBlock, pdfFontName, taxBreakdownRow } from "./shared";

export const classic: InvoiceTemplate = (sale, business, invoicing, cashierName) => ({
  pageSize: "A4",
  pageMargins: [40, 40, 40, 60],
  content: [
    {
      columns: [
        business.logoDataUrl ? { image: business.logoDataUrl, width: 70 } : { text: "" },
        [
          { text: business.name, style: "h1", alignment: "right" as const },
          ...businessContactLines(business, invoicing.showBusinessContact).map((c) => ({ ...c, alignment: "right" as const })),
        ],
      ],
    },
    { text: "INVOICE", style: "h2", margin: [0, 20, 0, 4] },
    {
      columns: [
        [{ text: `No: ${sale.invoiceNo}` }, { text: `Date: ${sale.date.slice(0, 10)}` }],
        [
          { text: `Bill to: ${sale.customerName ?? "Walk-in customer"}`, alignment: "right" as const },
          { text: `Type: ${sale.type}`, alignment: "right" as const },
        ],
      ],
      margin: [0, 0, 0, 12],
    },
    {
      table: {
        widths: ["*", 50, 80, 80],
        headerRows: 1,
        body: [
          [
            { text: "Item", bold: true },
            { text: "Qty", bold: true },
            { text: "Price", bold: true, alignment: "right" as const },
            { text: "Total", bold: true, alignment: "right" as const },
          ],
          ...sale.lines.map((l) => [
            l.name,
            String(l.qty),
            { text: formatMoney(l.unitPriceCents), alignment: "right" as const },
            { text: formatMoney(lineTotal(l)), alignment: "right" as const },
          ]),
        ],
      },
      layout: "lightHorizontalLines",
    },
    {
      alignment: "right" as const,
      margin: [0, 12, 0, 0],
      table: {
        widths: ["*", 100],
        body: [
          ["Subtotal", { text: formatMoney(sale.subtotalCents), alignment: "right" as const }],
          ["Discounts", { text: `-${formatMoney(sale.discountTotalCents)}`, alignment: "right" as const }],
          ...taxBreakdownRow(sale, invoicing.showTaxBreakdown),
          [
            { text: "TOTAL", bold: true },
            { text: formatMoney(sale.grandTotalCents), bold: true, alignment: "right" as const },
          ],
          ["Paid", { text: formatMoney(sale.paidCents), alignment: "right" as const }],
          ...(sale.balanceCents > 0
            ? [
                [
                  { text: "Balance due", bold: true },
                  { text: formatMoney(sale.balanceCents), bold: true, alignment: "right" as const },
                ],
              ]
            : []),
        ],
      },
      layout: "noBorders",
    },
    ...cashierLine(cashierName, invoicing.showCashierName),
    footerNoteBlock(business, invoicing.showFooterNote),
  ],
  styles: {
    h1: accentHeading(invoicing.accentColor, 16),
    h2: accentHeading(invoicing.accentColor, 20),
  },
  defaultStyle: { fontSize: 10, font: pdfFontName(invoicing.fontFamily) },
});
```

- [ ] **Step 4: Rewrite `modern.ts`**

Replace `src/invoicing/templates/modern.ts`:

```ts
import { formatMoney } from "@/domain/money";
import { lineTotal } from "@/domain/sale";
import type { InvoiceTemplate } from "./types";
import { accentHeading, businessContactLines, cashierLine, footerNoteBlock, pdfFontName, taxBreakdownRow } from "./shared";

export const modern: InvoiceTemplate = (sale, business, invoicing, cashierName) => ({
  pageSize: "A4",
  pageMargins: [40, 40, 40, 60],
  content: [
    {
      canvas: [{ type: "rect", x: 0, y: 0, w: 515, h: 4, color: invoicing.accentColor }],
    },
    {
      columns: [
        business.logoDataUrl ? { image: business.logoDataUrl, width: 70 } : { text: "" },
        [
          { text: business.name, style: "h1", alignment: "left" as const },
          ...businessContactLines(business, invoicing.showBusinessContact),
        ],
      ],
      margin: [0, 16, 0, 0],
    },
    { text: "INVOICE", style: "h2", margin: [0, 20, 0, 4] },
    {
      columns: [
        [{ text: `No: ${sale.invoiceNo}` }, { text: `Date: ${sale.date.slice(0, 10)}` }],
        [
          { text: `Bill to: ${sale.customerName ?? "Walk-in customer"}`, alignment: "right" as const },
          { text: `Type: ${sale.type}`, alignment: "right" as const },
        ],
      ],
      margin: [0, 0, 0, 12],
    },
    {
      table: {
        widths: ["*", 50, 80, 80],
        headerRows: 1,
        body: [
          [
            { text: "Item", bold: true },
            { text: "Qty", bold: true },
            { text: "Price", bold: true, alignment: "right" as const },
            { text: "Total", bold: true, alignment: "right" as const },
          ],
          ...sale.lines.map((l) => [
            l.name,
            String(l.qty),
            { text: formatMoney(l.unitPriceCents), alignment: "right" as const },
            { text: formatMoney(lineTotal(l)), alignment: "right" as const },
          ]),
        ],
      },
      layout: {
        fillColor: (row: number) => (row === 0 ? "#f1f5f9" : null),
        hLineWidth: () => 0.5,
        vLineWidth: () => 0,
        hLineColor: () => "#e2e8f0",
      },
    },
    {
      alignment: "right" as const,
      margin: [0, 12, 0, 0],
      table: {
        widths: ["*", 100],
        body: [
          ["Subtotal", { text: formatMoney(sale.subtotalCents), alignment: "right" as const }],
          ["Discounts", { text: `-${formatMoney(sale.discountTotalCents)}`, alignment: "right" as const }],
          ...taxBreakdownRow(sale, invoicing.showTaxBreakdown),
          [
            { text: "TOTAL", bold: true },
            { text: formatMoney(sale.grandTotalCents), bold: true, alignment: "right" as const },
          ],
          ["Paid", { text: formatMoney(sale.paidCents), alignment: "right" as const }],
          ...(sale.balanceCents > 0
            ? [
                [
                  { text: "Balance due", bold: true },
                  { text: formatMoney(sale.balanceCents), bold: true, alignment: "right" as const },
                ],
              ]
            : []),
        ],
      },
      layout: {
        fillColor: () => "#f8fafc",
        hLineWidth: () => 0,
        vLineWidth: () => 0,
        paddingLeft: () => 8,
        paddingRight: () => 8,
        paddingTop: () => 4,
        paddingBottom: () => 4,
      },
    },
    ...cashierLine(cashierName, invoicing.showCashierName),
    footerNoteBlock(business, invoicing.showFooterNote),
  ],
  styles: {
    h1: accentHeading(invoicing.accentColor, 16),
    h2: accentHeading(invoicing.accentColor, 20),
  },
  defaultStyle: { fontSize: 10, font: pdfFontName(invoicing.fontFamily) },
});
```

- [ ] **Step 5: Run the tests to verify they pass**

Run: `npx vitest run src/invoicing/templates/templates.test.ts`
Expected: PASS (8 tests — 4 per template × 2 templates)

- [ ] **Step 6: Run the full frontend build to catch any remaining call-site type errors**

Run: `npm run build`
Expected: TypeScript errors at any call site still passing only 2 arguments to a template function (these are fixed in Task 7) — confirm the errors are ONLY in `printService.ts`/`InvoicesPage.tsx`/`PosPage.tsx` (Task 7's files), not in `classic.ts`/`modern.ts`/`shared.ts` themselves. This is expected and fine at this point in the plan; do not fix those other files here.

- [ ] **Step 7: Commit**

```bash
git add src/invoicing/templates/classic.ts src/invoicing/templates/modern.ts src/invoicing/templates/templates.test.ts
git commit -m "refactor(desktop): classic/modern templates use shared style helpers and the extended signature"
```

---

### Task 5: Frontend — bundle the serif font and add the Formal template

**Files:**
- Create: `src/invoicing/fonts/ptSerifBase64.ts`
- Modify: `src/invoicing/pdf.ts`
- Create: `src/invoicing/templates/formal.ts`
- Modify: `src/invoicing/templates/index.ts`
- Modify: `src/invoicing/templates/templates.test.ts` (already updated by Task 4 to loop over `TEMPLATES` — no further change needed here beyond the new template being included automatically)

**Interfaces:**
- Consumes: `InvoiceTemplate` type and `shared.ts` helpers from Task 3.
- Produces: `TEMPLATES` (from `./index`) gains a `"formal"` key. Task 6/7/8 rely on `"formal"` being a valid `TemplateId`.

- [ ] **Step 1: Generate the serif font's base64 TypeScript module**

This is a one-time, reproducible generation step (verified working during design — a `.woff`/`.woff2` font does NOT work with pdfmake's embedder; this exact package's raw `.ttf` does).

Run:
```bash
npm install --no-save @expo-google-fonts/pt-serif
node -e "
const fs = require('fs');
const b64 = fs.readFileSync('node_modules/@expo-google-fonts/pt-serif/400Regular/PTSerif_400Regular.ttf').toString('base64');
fs.writeFileSync('src/invoicing/fonts/ptSerifBase64.ts', 'export const PT_SERIF_REGULAR_BASE64 = \"' + b64 + '\";\n');
"
```
Expected: `src/invoicing/fonts/ptSerifBase64.ts` is created, containing one line exporting a long base64 string constant. `--no-save` means `package.json` is untouched — the npm package was only a source to extract from, not a runtime dependency.

- [ ] **Step 2: Register the Serif font in `pdf.ts`**

In `src/invoicing/pdf.ts`, add after the existing `pdfMake.addVirtualFileSystem(vfs);` line:

```ts
import { PT_SERIF_REGULAR_BASE64 } from "./fonts/ptSerifBase64";

pdfMake.addVirtualFileSystem({ ...vfs, "PTSerif-Regular.ttf": PT_SERIF_REGULAR_BASE64 });
pdfMake.addFonts({
  Roboto: {
    normal: "Roboto-Regular.ttf",
    bold: "Roboto-Medium.ttf",
    italics: "Roboto-Italic.ttf",
    bolditalics: "Roboto-MediumItalic.ttf",
  },
  Serif: {
    normal: "PTSerif-Regular.ttf",
    bold: "PTSerif-Regular.ttf",
    italics: "PTSerif-Regular.ttf",
    bolditalics: "PTSerif-Regular.ttf",
  },
});
```

(The `Roboto` re-declaration is necessary — `pdfMake.addFonts` replaces the font dictionary rather than merging into pdfmake's internal default, so both families must be declared together in one call. Only one weight/style variant of the serif font is bundled — `bold`/`italics`/`bolditalics` all point at the same regular file, meaning bold/italic serif text will render as regular-weight serif rather than true bold/italic. This is consistent with this design's scope: a font *choice*, not a full font family with all 4 weights — acceptable since none of the 3 templates currently apply `bold: true` to body text in a way that depends on a true separate bold file existing, only to `defaultStyle`-level headers via `accentHeading`'s own `bold: true`, which pdfmake synthesizes visually from the `normal` glyph outlines when no distinct bold file is registered.)

- [ ] **Step 3: Write the failing test for the Formal template**

`templates.test.ts` (from Task 4) already asserts against `Object.entries(TEMPLATES)`, so once `formal` is registered in Step 5 below, its existing 4 assertions (invoice number/totals, `showBusinessContact`, `showCashierName`, accent color) automatically cover the new template — no separate test file is needed here. Confirm this by re-running the existing suite now, before `formal.ts` exists:

Run: `npx vitest run src/invoicing/templates/templates.test.ts`
Expected: PASS (still 8 tests — `formal` isn't registered in `TEMPLATES` yet, so the loop doesn't include it yet)

- [ ] **Step 4: Create `formal.ts`**

Create `src/invoicing/templates/formal.ts` — a bordered header block, one tax line per applicable rate (this app only has a single flat tax rate per sale, so functionally one line, presented in its own bordered section rather than folded into the totals table like the other two templates), and a signature line:

```ts
import { formatMoney } from "@/domain/money";
import { lineTotal } from "@/domain/sale";
import type { InvoiceTemplate } from "./types";
import { accentHeading, businessContactLines, cashierLine, footerNoteBlock, pdfFontName, taxBreakdownRow } from "./shared";

export const formal: InvoiceTemplate = (sale, business, invoicing, cashierName) => ({
  pageSize: "A4",
  pageMargins: [40, 40, 40, 80],
  content: [
    {
      table: {
        widths: ["*"],
        body: [
          [
            {
              border: [false, false, false, false],
              columns: [
                business.logoDataUrl ? { image: business.logoDataUrl, width: 60 } : { text: "" },
                [
                  { text: business.name, style: "h1" },
                  ...businessContactLines(business, invoicing.showBusinessContact),
                ],
              ],
            },
          ],
        ],
      },
      layout: {
        hLineWidth: () => 1,
        vLineWidth: () => 1,
        hLineColor: () => invoicing.accentColor,
        vLineColor: () => invoicing.accentColor,
        paddingLeft: () => 12,
        paddingRight: () => 12,
        paddingTop: () => 10,
        paddingBottom: () => 10,
      },
      margin: [0, 0, 0, 16],
    },
    { text: "INVOICE", style: "h2", margin: [0, 0, 0, 4] },
    {
      columns: [
        [{ text: `No: ${sale.invoiceNo}` }, { text: `Date: ${sale.date.slice(0, 10)}` }],
        [
          { text: `Bill to: ${sale.customerName ?? "Walk-in customer"}`, alignment: "right" as const },
          { text: `Type: ${sale.type}`, alignment: "right" as const },
        ],
      ],
      margin: [0, 0, 0, 12],
    },
    {
      table: {
        widths: ["*", 50, 80, 80],
        headerRows: 1,
        body: [
          [
            { text: "Item", bold: true, fillColor: invoicing.accentColor, color: "#ffffff" },
            { text: "Qty", bold: true, fillColor: invoicing.accentColor, color: "#ffffff" },
            { text: "Price", bold: true, alignment: "right" as const, fillColor: invoicing.accentColor, color: "#ffffff" },
            { text: "Total", bold: true, alignment: "right" as const, fillColor: invoicing.accentColor, color: "#ffffff" },
          ],
          ...sale.lines.map((l) => [
            l.name,
            String(l.qty),
            { text: formatMoney(l.unitPriceCents), alignment: "right" as const },
            { text: formatMoney(lineTotal(l)), alignment: "right" as const },
          ]),
        ],
      },
      layout: "lightHorizontalLines",
    },
    {
      alignment: "right" as const,
      margin: [0, 12, 0, 0],
      table: {
        widths: ["*", 100],
        body: [
          ["Subtotal", { text: formatMoney(sale.subtotalCents), alignment: "right" as const }],
          ["Discounts", { text: `-${formatMoney(sale.discountTotalCents)}`, alignment: "right" as const }],
          ...taxBreakdownRow(sale, invoicing.showTaxBreakdown),
          [
            { text: "TOTAL", bold: true },
            { text: formatMoney(sale.grandTotalCents), bold: true, alignment: "right" as const },
          ],
          ["Paid", { text: formatMoney(sale.paidCents), alignment: "right" as const }],
          ...(sale.balanceCents > 0
            ? [
                [
                  { text: "Balance due", bold: true },
                  { text: formatMoney(sale.balanceCents), bold: true, alignment: "right" as const },
                ],
              ]
            : []),
        ],
      },
      layout: "noBorders",
    },
    ...cashierLine(cashierName, invoicing.showCashierName),
    { text: "", margin: [0, 40, 0, 0] },
    {
      columns: [
        { text: "_______________________\nAuthorized signature", alignment: "left" as const },
        { text: "" },
      ],
    },
    footerNoteBlock(business, invoicing.showFooterNote),
  ],
  styles: {
    h1: accentHeading(invoicing.accentColor, 16),
    h2: accentHeading(invoicing.accentColor, 20),
  },
  defaultStyle: { fontSize: 10, font: pdfFontName(invoicing.fontFamily) },
});
```

- [ ] **Step 5: Register `formal` in the templates index**

Replace `src/invoicing/templates/index.ts`:

```ts
import type { InvoiceTemplate } from "./types";
import { classic } from "./classic";
import { modern } from "./modern";
import { formal } from "./formal";

export const TEMPLATES: Record<"classic" | "modern" | "formal", InvoiceTemplate> = { classic, modern, formal };
export type TemplateId = keyof typeof TEMPLATES;
```

- [ ] **Step 6: Run the tests to verify they pass**

Run: `npx vitest run src/invoicing/templates/templates.test.ts`
Expected: PASS (12 tests — 4 per template × 3 templates now)

- [ ] **Step 7: Commit**

```bash
git add src/invoicing/fonts/ptSerifBase64.ts src/invoicing/pdf.ts src/invoicing/templates/formal.ts src/invoicing/templates/index.ts
git commit -m "feat(desktop): bundle a serif font and add the Formal invoice template"
```

---

### Task 6: Frontend — receipt field-visibility toggles

**Files:**
- Modify: `src/invoicing/receipt.ts`
- Create: `src/invoicing/receipt.test.ts`

**Interfaces:**
- Consumes: `InvoicingSettings` type from Task 3.
- Produces: `receiptHtml(sale, business, invoicing)` — Task 7's `printReceipt` call sites rely on this 3-argument signature.

- [ ] **Step 1: Write the failing test**

Create `src/invoicing/receipt.test.ts`:

```ts
import { describe, expect, it } from "vitest";
import { receiptHtml } from "./receipt";
import { DEFAULT_INVOICING } from "@/data/schemas";
import type { BusinessSettings, InvoicingSettings, SaleDoc } from "@/data/schemas";

const business: BusinessSettings = { name: "Nova Mart", address: "123 Main St", phone: "0771234567", footerNote: "Custom footer" };

const sale: SaleDoc = {
  invoiceNo: "INV-260720-A001",
  type: "retail",
  lines: [{ productId: "p", name: "Rice", qty: 1, unitPriceCents: 100000, unitCostCents: 80000, discount: null }],
  subtotalCents: 100000,
  lineDiscountCents: 0,
  invoiceDiscountCents: 0,
  discountTotalCents: 0,
  taxCents: 0,
  grandTotalCents: 100000,
  currency: "LKR",
  paidCents: 100000,
  balanceCents: 0,
  paymentMethod: "cash",
  status: "paid",
  cashierUid: "u",
  date: "2026-07-20T10:00:00.000Z",
};

describe("receiptHtml", () => {
  it("includes business contact and footer note by default", () => {
    const html = receiptHtml(sale, business, DEFAULT_INVOICING);
    expect(html).toContain("123 Main St");
    expect(html).toContain("0771234567");
    expect(html).toContain("Custom footer");
  });

  it("omits business contact when showBusinessContact is false", () => {
    const invoicing: InvoicingSettings = { ...DEFAULT_INVOICING, showBusinessContact: false };
    const html = receiptHtml(sale, business, invoicing);
    expect(html).not.toContain("123 Main St");
    expect(html).not.toContain("0771234567");
  });

  it("omits the footer note when showFooterNote is false", () => {
    const invoicing: InvoicingSettings = { ...DEFAULT_INVOICING, showFooterNote: false };
    const html = receiptHtml(sale, business, invoicing);
    expect(html).not.toContain("Custom footer");
  });
});
```

- [ ] **Step 2: Run the test to verify it fails**

Run: `npx vitest run src/invoicing/receipt.test.ts`
Expected: FAIL — `receiptHtml` currently only accepts 2 arguments.

- [ ] **Step 3: Update `receipt.ts`**

In `src/invoicing/receipt.ts`, change the function signature and the two now-conditional lines:

```ts
import { formatMoney } from "@/domain/money";
import { lineTotal } from "@/domain/sale";
import type { BusinessSettings, InvoicingSettings, SaleDoc } from "@/data/schemas";

export function receiptHtml(sale: SaleDoc, business: BusinessSettings, invoicing: InvoicingSettings): string {
  const rows = sale.lines
    .map(
      (l) => `
    <tr><td colspan="2">${esc(l.name)}</td></tr>
    <tr><td>${l.qty} x ${formatMoney(l.unitPriceCents)}</td>
        <td class="r">${formatMoney(lineTotal(l))}</td></tr>`,
    )
    .join("");
  const contactLine = invoicing.showBusinessContact
    ? `${esc(business.address ?? "")}<br>${esc(business.phone ?? "")}`
    : "";
  const footerLine = invoicing.showFooterNote ? esc(business.footerNote ?? "Thank you!") : "";
  return `<!doctype html><html><head><meta charset="utf-8"><style>
    @page { size: 80mm auto; margin: 2mm; }
    body { width: 72mm; font: 12px/1.35 "Courier New", monospace; margin: 0; }
    .c { text-align: center; } .r { text-align: right; }
    table { width: 100%; border-collapse: collapse; }
    hr { border: none; border-top: 1px dashed #000; }
    .tot { font-weight: bold; font-size: 14px; }
  </style></head><body>
    <div class="c"><b>${esc(business.name)}</b><br>${contactLine}</div>
    <hr>
    <div>${esc(sale.invoiceNo)}<br>${sale.date.slice(0, 19).replace("T", " ")}<br>${esc(sale.customerName ?? "Walk-in")}</div>
    <hr>
    <table>${rows}</table>
    <hr>
    <table>
      <tr><td>Subtotal</td><td class="r">${formatMoney(sale.subtotalCents)}</td></tr>
      ${sale.discountTotalCents ? `<tr><td>Discount</td><td class="r">-${formatMoney(sale.discountTotalCents)}</td></tr>` : ""}
      ${sale.taxCents ? `<tr><td>Tax</td><td class="r">${formatMoney(sale.taxCents)}</td></tr>` : ""}
      <tr class="tot"><td>TOTAL</td><td class="r">${formatMoney(sale.grandTotalCents)}</td></tr>
      <tr><td>Paid</td><td class="r">${formatMoney(sale.paidCents)}</td></tr>
      ${sale.balanceCents ? `<tr><td>Due</td><td class="r">${formatMoney(sale.balanceCents)}</td></tr>` : ""}
    </table>
    <hr>
    <div class="c">${footerLine}</div>
  </body></html>`;
}

function esc(s: string): string {
  return s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
}
```

- [ ] **Step 4: Run the test to verify it passes**

Run: `npx vitest run src/invoicing/receipt.test.ts`
Expected: PASS (3 tests)

- [ ] **Step 5: Commit**

```bash
git add src/invoicing/receipt.ts src/invoicing/receipt.test.ts
git commit -m "feat(desktop): add business-contact and footer-note toggles to the thermal receipt"
```

---

### Task 7: Frontend — wire the new signatures through printService and call sites

**Files:**
- Modify: `src/invoicing/printService.ts`
- Modify: `src/features/invoices/InvoicesPage.tsx`
- Modify: `src/features/pos/PosPage.tsx`

**Interfaces:**
- Consumes: the extended `InvoiceTemplate` signature (Task 3/4/5) and `receiptHtml` signature (Task 6).
- Produces: `downloadInvoicePdf(sale, business, invoicing, cashierName)`, `printInvoicePdf(sale, business, invoicing, cashierName)`, `printReceipt(sale, business, invoicing)` — final signatures; no later task changes these further.

- [ ] **Step 1: Update `printService.ts`**

Replace `src/invoicing/printService.ts`:

```ts
import type { BusinessSettings, InvoicingSettings, SaleDoc } from "@/data/schemas";
import { downloadPdf, openPdf } from "./pdf";
import { TEMPLATES } from "./templates";
import { receiptHtml } from "./receipt";

export function downloadInvoicePdf(
  sale: SaleDoc,
  business: BusinessSettings,
  invoicing: InvoicingSettings,
  cashierName: string | undefined,
): void {
  downloadPdf(TEMPLATES[invoicing.template](sale, business, invoicing, cashierName), `${sale.invoiceNo}.pdf`);
}
export function printInvoicePdf(
  sale: SaleDoc,
  business: BusinessSettings,
  invoicing: InvoicingSettings,
  cashierName: string | undefined,
): void {
  openPdf(TEMPLATES[invoicing.template](sale, business, invoicing, cashierName));
}

export async function printReceipt(sale: SaleDoc, business: BusinessSettings, invoicing: InvoicingSettings): Promise<void> {
  const html = receiptHtml(sale, business, invoicing);
  if (window.novapos?.printReceipt) {
    await window.novapos.printReceipt(html); // Electron: silent to configured printer
    return;
  }
  const frame = document.createElement("iframe");
  frame.style.position = "fixed";
  frame.style.right = "100%";
  document.body.appendChild(frame);
  frame.contentDocument!.write(html);
  frame.contentDocument!.close();
  frame.contentWindow!.print();
  setTimeout(() => frame.remove(), 5000);
}
```

(`printInvoicePdf` has no current call site in the app — same as before this plan — but its signature must stay consistent with `downloadInvoicePdf`, which does have one.)

- [ ] **Step 2: Resolve and pass the cashier name in `InvoicesPage.tsx`**

In `src/features/invoices/InvoicesPage.tsx`, `useAuth` is already imported (`import { useAuth } from "@/auth/AuthProvider";`) — add one new import alongside the existing ones:
```ts
import { usersRepo } from "@/data/repositories/users";
```

Change the existing `const { isAdmin, uid } = useAuth();` line to also destructure `user`:

```ts
const { isAdmin, uid, user } = useAuth();
```

Add state and effect, near the existing `business`/`invoicing` state:

```ts
const [cashierNames, setCashierNames] = useState<Record<string, string>>({});

useEffect(() => {
  if (!isAdmin) return;
  // list_users (behind usersRepo.watchAll) is require_admin-gated server-side --
  // a cashier session can only ever see their own sales here anyway (see
  // effectiveFilters above), so their own name from useAuth() below covers
  // that case without needing this admin-only lookup.
  return usersRepo.watchAll((users) => {
    setCashierNames(Object.fromEntries(users.map((u) => [u.id, u.name])));
  });
}, [isAdmin]);

function resolveCashierName(cashierUid: string): string | undefined {
  if (!isAdmin) return cashierUid === uid ? (user?.name ?? undefined) : undefined;
  return cashierNames[cashierUid];
}
```

Update the `InvoiceDetailDialog` wiring at the bottom of the component:

```tsx
<InvoiceDetailDialog
  open={!!viewing}
  onClose={() => setViewing(null)}
  sale={viewing}
  onPrintA4={(s) => downloadInvoicePdf(s, business, invoicing, resolveCashierName(s.cashierUid))}
  onPrintReceipt={(s) => void printReceipt(s, business, invoicing)}
/>
```

- [ ] **Step 3: Update `PosPage.tsx`**

In `src/features/pos/PosPage.tsx`, find the existing `printReceipt(sale, business)` call (around line 98) and confirm `invoicing` (an `InvoicingSettings` value) is already loaded in this component the same way `business` is — if so, change the call to `printReceipt(sale, business, invoicing)`. If `invoicing` isn't already loaded here, add it the same way `business` is loaded (check `settingsRepo.watchInvoicing` usage elsewhere, e.g. `InvoicesPage.tsx`, for the exact pattern to mirror).

- [ ] **Step 4: Run the full frontend build to confirm no remaining type errors**

Run: `npm run build`
Expected: clean build, 0 TypeScript errors.

- [ ] **Step 5: Run the full frontend test suite**

Run: `npx vitest run`
Expected: all tests pass (no test in this codebase currently covers `PosPage.tsx`'s exact `printReceipt` call site or `InvoicesPage.tsx`'s cashier-name resolution directly — if `PosPage.test.tsx` or `InvoicesPage.test.tsx` exist and assert on the old 2-argument call, update their mocks/assertions to the new signature).

- [ ] **Step 6: Commit**

```bash
git add src/invoicing/printService.ts src/features/invoices/InvoicesPage.tsx src/features/pos/PosPage.tsx
git commit -m "feat(desktop): thread invoicing settings and resolved cashier name through print call sites"
```

---

### Task 8: Frontend — Settings UI controls (template, color, font, visibility toggles)

**Files:**
- Modify: `src/features/settings/InvoicingTab.tsx`
- Create: `src/features/settings/InvoicingTab.test.tsx` (if no test file already exists for this component — check first)

**Interfaces:**
- Consumes: extended `invoicingSettingsSchema`/`InvoicingSettings` from Task 3.
- Produces: nothing new consumed by later tasks other than the rendered controls Task 9 adds a preview pane alongside.

- [ ] **Step 1: Write the failing test**

No `InvoicingTab.test.tsx` exists yet (confirmed during design) — create it fresh.

Add to (or create) `src/features/settings/InvoicingTab.test.tsx`:

```tsx
import { describe, it, expect, vi, beforeEach } from "vitest";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { InvoicingTab } from "./InvoicingTab";

const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invokeMock(...args) }));

describe("InvoicingTab", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "get_invoicing_settings") return Promise.resolve(null);
      if (cmd === "save_invoicing_settings") return Promise.resolve({});
      return Promise.resolve(undefined);
    });
  });

  it("offers Formal as a template option", async () => {
    render(<InvoicingTab />);
    const user = userEvent.setup();
    await user.click(screen.getByRole("combobox"));
    expect(screen.getByText("Formal")).toBeInTheDocument();
  });

  it("saves the accent color, font, and visibility toggles", async () => {
    render(<InvoicingTab />);
    const user = userEvent.setup();

    const colorInput = screen.getByLabelText(/accent color/i);
    await user.clear(colorInput);
    await user.type(colorInput, "#ff5500");

    await user.click(screen.getByLabelText(/show business address/i));
    await user.click(screen.getByRole("button", { name: /save/i }));

    expect(invokeMock).toHaveBeenCalledWith(
      "save_invoicing_settings",
      expect.objectContaining({ accentColor: "#ff5500", showBusinessContact: false }),
    );
  });
});
```

(If reading the actual `InvokeArgs` shape reveals `save_invoicing_settings` is called with snake_case keys instead of camelCase — check `settingsRepo.saveInvoicing`'s actual `invoke(...)` call in `src/data/repositories/settings.ts` first and match whatever convention it already uses, since Tauri's `invoke` argument-name convention is set by that repository function, not by this test's assumption.)

- [ ] **Step 2: Run the test to verify it fails**

Run: `npx vitest run src/features/settings/InvoicingTab.test.tsx`
Expected: FAIL — "Formal" not found, accent color label not found.

- [ ] **Step 3: Add the new controls to `InvoicingTab.tsx`**

In `src/features/settings/InvoicingTab.tsx`, update `TEMPLATE_DESCRIPTIONS`:

```ts
const TEMPLATE_DESCRIPTIONS: Record<InvoicingSettings["template"], string> = {
  classic: "Simple, compact layout — best for narrow thermal receipt printers.",
  modern: "Wider layout with a logo header — best for A4/letter printing.",
  formal: "Bordered header, itemized tax line, and a signature area — best for formal/business invoices.",
};
```

Add `"formal"` as a `SelectItem` right after the existing `"modern"` one:

```tsx
<SelectItem value="formal">Formal</SelectItem>
```

Add, after the existing tax-rate `Input` block and before the final `<Button type="submit">`:

```tsx
<div>
  <Label htmlFor="invAccentColor">Accent color</Label>
  <Controller
    name="accentColor"
    control={form.control}
    render={({ field }) => (
      <input
        id="invAccentColor"
        type="color"
        value={field.value}
        onChange={(e) => field.onChange(e.target.value)}
        className="h-9 w-16 rounded border"
      />
    )}
  />
</div>
<div>
  <Label>Font</Label>
  <Controller
    name="fontFamily"
    control={form.control}
    render={({ field }) => (
      <Select value={field.value} onValueChange={field.onChange}>
        <SelectTrigger>
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          <SelectItem value="sans">Sans-serif</SelectItem>
          <SelectItem value="serif">Serif</SelectItem>
        </SelectContent>
      </Select>
    )}
  />
</div>
<div className="flex items-center gap-2">
  <Controller
    name="showBusinessContact"
    control={form.control}
    render={({ field }) => (
      <Switch id="invShowBusinessContact" checked={field.value} onCheckedChange={field.onChange} />
    )}
  />
  <Label htmlFor="invShowBusinessContact">Show business address &amp; phone</Label>
</div>
<div className="flex items-center gap-2">
  <Controller
    name="showFooterNote"
    control={form.control}
    render={({ field }) => (
      <Switch id="invShowFooterNote" checked={field.value} onCheckedChange={field.onChange} />
    )}
  />
  <Label htmlFor="invShowFooterNote">Show footer note</Label>
</div>
<div className="flex items-center gap-2">
  <Controller
    name="showTaxBreakdown"
    control={form.control}
    render={({ field }) => (
      <Switch id="invShowTaxBreakdown" checked={field.value} onCheckedChange={field.onChange} />
    )}
  />
  <Label htmlFor="invShowTaxBreakdown">Show tax breakdown</Label>
</div>
<div className="flex items-center gap-2">
  <Controller
    name="showCashierName"
    control={form.control}
    render={({ field }) => (
      <Switch id="invShowCashierName" checked={field.value} onCheckedChange={field.onChange} />
    )}
  />
  <Label htmlFor="invShowCashierName">Show cashier name</Label>
</div>
```

- [ ] **Step 4: Run the tests to verify they pass**

Run: `npx vitest run src/features/settings/InvoicingTab.test.tsx`
Expected: PASS (2 tests, plus any pre-existing tests in this file still passing)

- [ ] **Step 5: Commit**

```bash
git add src/features/settings/InvoicingTab.tsx src/features/settings/InvoicingTab.test.tsx
git commit -m "feat(desktop): add accent color, font, template, and field-visibility controls to Invoicing settings"
```

---

### Task 9: Frontend — sample data and live preview

**Files:**
- Create: `src/invoicing/sampleData.ts`
- Create: `src/features/settings/InvoicePreview.tsx`
- Create: `src/features/settings/InvoicePreview.test.tsx`
- Modify: `src/features/settings/InvoicingTab.tsx`

**Interfaces:**
- Consumes: `TEMPLATES`/`TemplateId` (Task 5), `InvoicingSettings` form state (Task 8).
- Produces: nothing consumed by later tasks — this is the final feature piece.

- [ ] **Step 1: Create the sample data**

Create `src/invoicing/sampleData.ts`:

```ts
import type { SaleDoc } from "@/data/schemas";

export const SAMPLE_SALE: SaleDoc = {
  invoiceNo: "INV-260101-A001",
  type: "retail",
  customerName: "Sample Customer",
  lines: [
    { productId: "sample-1", name: "Sample Item A", qty: 2, unitPriceCents: 50000, unitCostCents: 30000, discount: null },
    { productId: "sample-2", name: "Sample Item B", qty: 1, unitPriceCents: 150000, unitCostCents: 100000, discount: null },
  ],
  subtotalCents: 250000,
  lineDiscountCents: 0,
  invoiceDiscountCents: 0,
  discountTotalCents: 0,
  taxRatePct: 10,
  taxCents: 25000,
  grandTotalCents: 275000,
  currency: "LKR",
  paidCents: 275000,
  balanceCents: 0,
  paymentMethod: "cash",
  status: "paid",
  cashierUid: "sample-cashier",
  date: "2026-01-01T10:00:00.000Z",
};

export const SAMPLE_CASHIER_NAME = "Sample Cashier";
```

- [ ] **Step 2: Write the failing test for `InvoicePreview`**

Create `src/features/settings/InvoicePreview.test.tsx`:

```tsx
import { describe, it, expect, vi } from "vitest";
import { render, waitFor } from "@testing-library/react";
import { InvoicePreview } from "./InvoicePreview";
import { DEFAULT_INVOICING } from "@/data/schemas";

vi.mock("pdfmake/build/pdfmake", () => ({
  default: {
    createPdf: () => ({
      getDataUrl: (cb: (url: string) => void) => cb("data:application/pdf;base64,FAKE"),
    }),
    addVirtualFileSystem: vi.fn(),
    addFonts: vi.fn(),
  },
}));
vi.mock("pdfmake/build/vfs_fonts", () => ({ default: {} }));

describe("InvoicePreview", () => {
  it("renders an iframe with the generated PDF data URL", async () => {
    const { container } = render(
      <InvoicePreview invoicing={DEFAULT_INVOICING} business={{ name: "Nova Mart" }} />,
    );
    await waitFor(() => {
      const iframe = container.querySelector("iframe");
      expect(iframe?.getAttribute("src")).toBe("data:application/pdf;base64,FAKE");
    });
  });

  it("shows an unavailable message if PDF generation throws", async () => {
    const pdfMake = (await import("pdfmake/build/pdfmake")).default as any;
    pdfMake.createPdf = () => {
      throw new Error("boom");
    };
    const { findByText } = render(
      <InvoicePreview invoicing={DEFAULT_INVOICING} business={{ name: "Nova Mart" }} />,
    );
    expect(await findByText(/preview unavailable/i)).toBeInTheDocument();
  });
});
```

- [ ] **Step 3: Run the test to verify it fails**

Run: `npx vitest run src/features/settings/InvoicePreview.test.tsx`
Expected: FAIL — `Failed to resolve import "./InvoicePreview"`

- [ ] **Step 4: Create `InvoicePreview.tsx`**

Create `src/features/settings/InvoicePreview.tsx`:

```tsx
import { useEffect, useState } from "react";
import pdfMake from "pdfmake/build/pdfmake";
import type { BusinessSettings, InvoicingSettings } from "@/data/schemas";
import { TEMPLATES } from "@/invoicing/templates";
import { SAMPLE_SALE, SAMPLE_CASHIER_NAME } from "@/invoicing/sampleData";
import { useDebounced } from "@/ui/useDebounced";

export function InvoicePreview({
  invoicing,
  business,
}: {
  invoicing: InvoicingSettings;
  business: BusinessSettings;
}) {
  const [dataUrl, setDataUrl] = useState<string | null>(null);
  const [failed, setFailed] = useState(false);
  // Debounced so rapid edits (e.g. dragging the color picker) don't
  // regenerate the PDF on every intermediate value.
  const debounced = useDebounced(invoicing, 300);

  useEffect(() => {
    setFailed(false);
    try {
      const def = TEMPLATES[debounced.template](SAMPLE_SALE, business, debounced, SAMPLE_CASHIER_NAME);
      const pdfDoc = pdfMake.createPdf(def);
      pdfDoc.getDataUrl((url: string) => setDataUrl(url));
    } catch {
      setFailed(true);
    }
  }, [debounced, business]);

  if (failed) {
    return <p className="text-sm text-muted-foreground">Preview unavailable</p>;
  }
  if (!dataUrl) {
    return <p className="text-sm text-muted-foreground">Generating preview…</p>;
  }
  return <iframe title="Invoice preview" src={dataUrl} className="h-[600px] w-full rounded border" />;
}
```

(`src/ui/useDebounced.ts` is already generic — `useDebounced<T>(value: T, ms = 300): T` — confirmed during design, so it works as-is for the `InvoicingSettings` object above with no changes needed to that file.)

- [ ] **Step 5: Run the test to verify it passes**

Run: `npx vitest run src/features/settings/InvoicePreview.test.tsx`
Expected: PASS (2 tests)

- [ ] **Step 6: Wire the preview into `InvoicingTab.tsx`**

In `src/features/settings/InvoicingTab.tsx`, add the import:

```ts
import { InvoicePreview } from "./InvoicePreview";
import { settingsRepo } from "@/data/repositories/settings";
import { DEFAULT_BUSINESS, type BusinessSettings } from "@/data/schemas";
```

(Merge with existing imports rather than duplicating if any of these are already imported in this file.)

Add business-settings state near the top of the `InvoicingTab` component function (this tab needs the real logo/name for a representative preview, same as `InvoicesPage.tsx` already does):

```ts
const [business, setBusiness] = useState<BusinessSettings>(DEFAULT_BUSINESS);
useEffect(() => settingsRepo.watchBusiness(setBusiness), []);
```

Watch the full in-progress form state (not just the saved `settings`) and render the preview — add near the end of the component's JSX, inside the `<form>`, after the last `Switch` control and before the `<Button type="submit">`:

```tsx
const liveInvoicing = form.watch();
```

```tsx
<div>
  <Label>Preview</Label>
  <InvoicePreview invoicing={liveInvoicing} business={business} />
</div>
```

- [ ] **Step 7: Run the full frontend test suite**

Run: `npx vitest run`
Expected: all tests pass.

- [ ] **Step 8: Commit**

```bash
git add src/invoicing/sampleData.ts src/features/settings/InvoicePreview.tsx src/features/settings/InvoicePreview.test.tsx src/features/settings/InvoicingTab.tsx
git commit -m "feat(desktop): add sample data and a live PDF preview to Invoicing settings"
```

---

### Task 10: Full verification pass

**Files:** none (verification only — fix whatever a step below surfaces, in whichever file actually needs it)

**Interfaces:**
- Consumes: the complete feature from Tasks 1-9.

- [ ] **Step 1: Run the full backend test suite**

Run: `cd src-tauri && cargo test --lib -- --test-threads=1`
Expected: all tests pass. (Reseed the shared dev Postgres first if a prior run wiped the `users` table — `cd src-tauri && cargo run --bin seed` — this project's own established gotcha.)

- [ ] **Step 2: Run the full frontend test suite**

Run: `npx vitest run`
Expected: all tests pass.

- [ ] **Step 3: Run the full production build**

Run: `npm run build`
Expected: clean build, 0 TypeScript errors.

- [ ] **Step 4: Run the existing e2e suite twice**

Run: `npm run test:e2e -- --reporter=list` (twice, back to back)
Expected: 10 passed both times. This feature touches `InvoicesPage.tsx`/`PosPage.tsx`'s print call sites and `InvoicingTab.tsx` — none of the 9 existing e2e specs click a print/download button or open the Invoicing tab today (confirm this is still true by checking `e2e/specs/*.ts` for "Invoicing"/"A4 Invoice"/"Thermal receipt" — if any spec DOES touch these, its assertions must still pass unchanged), so a clean pass here is mainly confirming no regression to navigation/rendering elsewhere, not new coverage of this feature.

- [ ] **Step 5: Manually verify every template × font × color combination produces a correct PDF**

Launch the app (`npm run tauri -- dev`, or build+run the debug binary as done during design), log in as admin, and for each of the 3 templates (Classic, Modern, Formal) × 2 fonts (Sans, Serif):
1. Go to Settings → Invoicing, pick the template and font, set a non-default accent color (e.g. `#ff5500`), save.
2. Confirm the live preview updates to reflect the change.
3. Open Invoices, pick any existing sale, click "A4 Invoice (PDF)".
4. Confirm the downloaded PDF: uses the selected font (serif has visible serifs; sans doesn't), uses the accent color on headings/accents, and matches the selected template's layout.

Then, with any one template selected: toggle each of the 4 show/hide switches off one at a time, save, regenerate the PDF, and confirm the corresponding element (address/phone, footer note, tax line, cashier name) is actually absent. Toggle the thermal-receipt-relevant ones (business contact, footer note) off and confirm via "Thermal receipt" too.

Finally, reset all settings back to their defaults (Classic, Sans, `#000000`, all toggles on) and confirm the resulting PDF is visually identical to a PDF generated before this feature existed (matches this design's core migration invariant).

- [ ] **Step 6: Commit** (only if Step 5 surfaced a real bug requiring a fix; otherwise nothing to commit for this task)

```bash
git add -A
git commit -m "test: verify invoice template customization end to end across templates, fonts, and toggles"
```
