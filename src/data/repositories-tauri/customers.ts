import { invoke } from "@tauri-apps/api/core";
import { customerSchema, type CustomerDoc } from "@/data/schemas";
import type { Page, WithId } from "@/data/repositories/helpers";

export interface CustomerFilters {
  type?: "retail" | "wholesale";
  duesOnly?: boolean;
}

interface CustomerRustRow {
  id: string;
  name: string;
  phone: string;
  email: string | null;
  address: string | null;
  type: "retail" | "wholesale";
  balanceCents: number;
  notes: string | null;
  active: boolean;
  updatedAt: string;
}

// nameLower exists only to support Firestore's case-insensitive prefix query
// (see the Firestore repo's prefixSearch on "nameLower") -- SQLite has no
// such column (search_customers_by_name uses LIKE ... COLLATE NOCASE
// directly on `name`), so it's derived here rather than read off the wire,
// matching the established Products pattern exactly.
function toDoc(row: CustomerRustRow): WithId<CustomerDoc> {
  return {
    id: row.id,
    name: row.name,
    nameLower: row.name.toLowerCase(),
    phone: row.phone,
    email: row.email ?? undefined,
    address: row.address ?? undefined,
    type: row.type,
    balanceCents: row.balanceCents,
    notes: row.notes ?? undefined,
    active: row.active,
  };
}

export const customersRepo = {
  async listPage(filters: CustomerFilters = {}, after?: unknown, pageSize = 25): Promise<Page<CustomerDoc>> {
    const [rows, cursor] = await invoke<[CustomerRustRow[], unknown]>("list_customers", {
      filters: { type: filters.type, duesOnly: filters.duesOnly },
      after,
      pageSize,
    });
    return { rows: rows.map(toDoc), cursor };
  },

  async searchByName(prefix: string, max = 10): Promise<WithId<CustomerDoc>[]> {
    const rows = await invoke<CustomerRustRow[]>("search_customers_by_name", { prefix, max });
    return rows.map(toDoc);
  },

  /** Customers who owe money, worst first, bounded — reports use only (never live). */
  async listWithDues(max = 100): Promise<WithId<CustomerDoc>[]> {
    const rows = await invoke<CustomerRustRow[]>("list_customers_with_dues", { max });
    return rows.map(toDoc);
  },

  /** Cheap single-command total; Rust sums balance_cents locally. */
  async getTotalDues(): Promise<number> {
    return invoke<number>("get_total_dues");
  },

  // balanceCents is deliberately never sent to create_customer/update_customer:
  // it's server/outbox-owned (only receive_payment's "balance_delta" outbox op
  // may ever change it, per the Phase 2b design spec §4 and the invariant
  // do_update_customer's Rust test `update_never_changes_balance_cents`
  // enforces). Real callers (CustomerFormDialog.tsx) always provide it in
  // `data` only to satisfy customerSchema's required field -- it's parsed
  // here purely for validation, then discarded before either invoke() call.
  async save(id: string | null, data: CustomerDoc): Promise<string> {
    const clean = customerSchema.parse({ ...data, nameLower: data.name.toLowerCase() });
    if (id) {
      const row = await invoke<CustomerRustRow>("update_customer", {
        id,
        name: clean.name,
        phone: clean.phone,
        email: clean.email,
        address: clean.address,
        type: clean.type,
        notes: clean.notes,
        active: clean.active,
      });
      return row.id;
    }
    const row = await invoke<CustomerRustRow>("create_customer", {
      name: clean.name,
      phone: clean.phone,
      email: clean.email,
      address: clean.address,
      type: clean.type,
      notes: clean.notes,
    });
    return row.id;
  },

  async deactivate(id: string): Promise<void> {
    await invoke<void>("deactivate_customer", { id });
  },
};
