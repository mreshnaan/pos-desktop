# ProductFormDialog Searchable Comboboxes Design

## Context

`ProductFormDialog.tsx`'s Category field uses a plain Radix `Select` (a fixed, unfiltered dropdown), and its Unit field is a free-text `Input`. Every other picker field in the app that selects from a set of named entities (customer, supplier, product-in-a-purchase-line) already uses `SearchCombobox` — a searchable, type-to-filter combobox (`src/ui/SearchCombobox.tsx`). This inconsistency was flagged directly by the user. This spec brings Category and Unit in line with the established pattern.

## Goals

- Category and Unit both become type-to-filter comboboxes, matching the visual/interaction pattern already used for Customer/Supplier/Product pickers elsewhere in the app.
- No backend changes, no new Tauri commands, no schema/migration changes.
- No behavior regression: both fields remain required (no clear-to-empty option), and Category must still show every existing category regardless of how many there are.

## Design

### Category

`ProductFormDialog.tsx` already receives a fully-loaded, unpaginated `categories: WithId<CategoryDoc>[]` prop (populated by `ProductsPage.tsx` via `categoriesRepo.watchAll`, which has no page limit — confirmed by reading `CategoriesPage.tsx`'s identical usage). Because the full list is already in memory, `SearchCombobox`'s `search` function is wired to a client-side case-insensitive substring filter over that existing array, wrapped in `Promise.resolve()` to match `SearchCombobox`'s `search: (prefix: string) => Promise<T[]>` signature — not a new network or local-SQLite round-trip, and critically, **not capped** at `SEARCH_RESULT_LIMIT` the way Customer/Supplier/Product search is. Every matching category is always shown, so behavior stays equivalent to today's `Select` (which also always shows the complete list) with type-to-filter added on top.

### Unit

Replaced with `SearchCombobox` over a new fixed, hardcoded array in `ProductFormDialog.tsx`:
`["pcs", "kg", "g", "L", "ml", "box", "dozen", "pack", "bag", "bottle"]`. Filtered the same client-side way as Category. This is a pure picker — no free-text entry, no "add a new unit" affordance. If a business needs a unit outside this list, extending the array is a one-line code change, not a data-migration concern (the underlying `unit` column is already a plain string with no enum constraint, so no schema change is needed if the list grows later).

### Non-goals

- No change to how `unit`/`categoryId` are validated (`productSchema` already requires both as non-empty strings — unchanged).
- No dynamic/DB-backed unit list (a real alternative considered and explicitly declined in favor of the simpler fixed list).
- No changes to any other form's Select/Input fields (e.g. `CustomerFormDialog`'s Type field, `ReceivePaymentDialog`'s Method field, `UserFormDialog`'s Role field) — out of scope for this request.

## Testing

- Existing vitest coverage for `ProductFormDialog.test.tsx` needs updating: any test currently interacting with the Category `Select` (`getByRole("combobox")` + `getByRole("listbox")` + click) should continue to work unchanged, since `SearchCombobox` uses the identical `role="combobox"`/`role="listbox"` pattern — the existing tests were already written against that pattern in mind (see `PurchaseFormDialog.test.tsx`'s identical interaction with its own `SearchCombobox` fields). Any new/adjusted assertions should explicitly cover: filtering the category list by typing, filtering the unit list by typing, and that both fields still enforce "required" (form won't submit without a selection).
- A separate, not-yet-merged branch (`e2e-test-infrastructure`) drives the Category field via `pickFromCombobox(page, page.getByRole("dialog").getByRole("combobox").first(), categoryName)` with no search text passed — this must keep working unchanged after both branches land, which is exactly why the "no result cap" requirement above is load-bearing, not cosmetic.
