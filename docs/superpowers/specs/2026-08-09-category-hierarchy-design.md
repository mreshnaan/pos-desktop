# Category Hierarchy (Sub-Categories) Design

**Status:** Approved by user, ready for implementation planning.

## Problem

Categories in novapos are currently a single flat table (`id`, `name`, `sort_order`, `active`, `updated_at`) with no parent/child relationship, in both the SQLite (local) and Postgres (sync) schemas. The user wants standard POS-style category hierarchy: a parent category (e.g. "Laptop") can have sub-categories under it (e.g. "Lenovo", "HP"), matching how mainstream retail POS systems (Square, Shopify POS, Lightspeed) structure catalogs.

## Scope

- **One level of nesting only**: a category is either top-level or a sub-category of a top-level category. A sub-category cannot itself have sub-categories. This matches standard POS conventions and keeps the UI, validation, and reporting simple.
- **Products** can be assigned to either a top-level category or a specific sub-category — whichever fits the shop's need. A product still holds exactly one `categoryId` (no schema change to products).
- **Explicitly deferred to a future change, not built now**: nesting deeper than one level, multi-category products, category-based report grouping (none exists today to extend). The schema is designed so deeper nesting is a validation-logic change later, not a migration — see Data Model below.

## Data Model

Add a single nullable `parent_id` column to `categories`, self-referencing the same table, in both migration sets:

**SQLite** (`src-tauri/migrations/sqlite/NNNN_categories_hierarchy.sql`):
```sql
ALTER TABLE categories ADD COLUMN parent_id text REFERENCES categories(id);
```

**Postgres** (`src-tauri/migrations/postgres/NNNN_categories_hierarchy.sql`):
```sql
ALTER TABLE categories
  ADD COLUMN parent_id uuid REFERENCES categories(id) DEFERRABLE INITIALLY DEFERRED;
```

The FK is `DEFERRABLE INITIALLY DEFERRED` on Postgres specifically so that a sync pull applying a new parent and its new child in the same transaction doesn't fail on insertion order — constraint checking happens at commit, not per-statement.

Existing rows get `parent_id = NULL` automatically (new nullable column, no backfill needed) — every category that exists today simply becomes top-level.

A category is a **sub-category** if `parent_id` is non-null. The one-level cap is enforced entirely in application validation (see below), not in the schema — so extending to deeper nesting later means changing that validation rule, not running a new migration.

### Name uniqueness

Categories currently have no uniqueness constraint on `name` at all (unlike `products.sku`, which has its own dedicated migration). This design introduces one: **a category's name must be unique, case-insensitively, among its siblings** — i.e. unique within the same `parent_id` (including the NULL group, so top-level names must be distinct from each other, and sub-category names must be distinct from their siblings under the same parent, but the same sub-category name can be reused under different parents, e.g. two different parents can each have a "Standard" sub-category).

Enforced with a partial unique index (active rows only, matching the soft-delete model):

**SQLite**:
```sql
CREATE UNIQUE INDEX categories_name_unique_per_parent
  ON categories (COALESCE(parent_id, ''), LOWER(name))
  WHERE active = 1;
```

**Postgres**:
```sql
CREATE UNIQUE INDEX categories_name_unique_per_parent
  ON categories (COALESCE(parent_id::text, ''), LOWER(name))
  WHERE active = true;
```

## Backend Validation (`src-tauri/src/commands/categories.rs`)

- **Create/update**: if `parent_id` is provided, reject the request unless the referenced category (a) exists, (b) is active, and (c) is itself top-level (`parent_id IS NULL`). This is what caps nesting at one level.
- **Name uniqueness**: reject create/update if an active sibling (same `parent_id`) already has the same name, case-insensitive. Return a clear error message distinguishing this from the DB-level constraint violation, so the frontend can show a friendly inline error rather than a raw SQL error.
- **Deactivate**: reject if the category has any active children (`SELECT COUNT(*) FROM categories WHERE parent_id = ? AND active = 1`). The admin must remove or reassign the sub-categories first. Error message should name the blocking sub-categories.

## Sync (`src-tauri/src/commands/sync/categories.rs`)

`parent_id` joins the existing outbox payload and the push/pull column lists. No new sync mechanism is needed — the existing per-row, last-write-wins model (comparing `updated_at`) carries over unchanged. The only structural change is the deferred FK described above, which removes any need for the sync code itself to order parent-before-child.

## Frontend

### Schema (`src/data/schemas.ts`)

```ts
export const categorySchema = z.object({
  name: z.string().min(1),
  sortOrder: z.number().int().min(0),
  active: z.boolean(),
  parentId: z.string().nullable(),
});
```

### Categories page (`src/features/categories/CategoriesPage.tsx`)

Table becomes two-level: top-level categories listed with their sub-categories indented directly beneath (always expanded — category counts in this app are small enough that collapsing adds complexity without real benefit).

### Category form (`src/features/categories/CategoryFormDialog.tsx`)

Adds an optional "Parent category" field using the existing `SearchCombobox` pattern (per this project's established searchable-picker convention), listing only active top-level categories, defaulting to "None (top-level)". When editing a category that already has active children, this field is disabled (a category with children can't become someone else's sub-category, since that would create two levels).

### Product pickers (`src/features/products/ProductFormDialog.tsx`, `ProductFiltersBar.tsx`)

The category `SearchCombobox` and filter dropdown become grouped/indented by parent (sub-categories shown nested under their parent's option), but the underlying value is still a single `categoryId` — no change to `products.categoryId` or `productSchema`, since a product can already point at any category row regardless of whether it's top-level or a sub-category.

## Testing

**Backend (Rust)**: valid parent accepted; using a sub-category as a parent rejected; duplicate name within the same parent rejected; same name allowed under different parents; deactivate blocked when active children exist; deactivate allowed once children are removed/reassigned.

**Frontend (Vitest)**: form renders and submits the parent picker correctly; parent field disables when editing a category with active children.

**E2E**: extends `e2e/specs/02-categories.spec.ts` — create a top-level category, create a sub-category under it, verify the indented list rendering, verify the product form's category picker shows both levels.

## Non-Goals

- Nesting deeper than one level (parent → child → grandchild).
- A product belonging to more than one category.
- Category-based report grouping (no such grouping exists today for this design to extend).
- The quotation/estimate document feature raised in the same conversation — unrelated, unbuilt, and out of scope for this design.
