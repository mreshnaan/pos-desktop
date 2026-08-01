import { invoke } from "@tauri-apps/api/core";
import type { PurchaseDoc } from "@/data/schemas";
import type { Cursor, Page, WithId } from "./helpers";

// PurchaseLineInput/PurchaseFilters used to be imported from the Firebase
// repositories/purchases.ts (same field shapes, kept in sync by hand) since
// several feature files (PurchasesPage.tsx, PurchaseLinesEditor.tsx,
// PurchaseFiltersBar.tsx) import these types from the unaliased
// "@/data/repositories/purchases" path. Now that this file *is* that path
// (after the repositories-tauri -> repositories rename), the types are
// defined and exported directly here instead of importing them from a
// Firebase module that no longer exists.
export interface PurchaseLineInput {
  productId: string;
  name: string;
  qty: number;
  unitCostCents: number;
}

export interface PurchaseFilters {
  supplierId?: string;
  dateFrom?: string; // ISO
  dateTo?: string; // ISO
}

interface PurchaseRustRow {
  id: string;
  supplierId: string | null;
  supplierName: string | null;
  totalCents: number;
  date: string;
  createdBy: string;
  lines: { productId: string; name: string; qty: number; unitCostCents: number }[];
}

function toDoc(row: PurchaseRustRow): WithId<PurchaseDoc> {
  return {
    id: row.id,
    supplierId: row.supplierId ?? undefined,
    supplierName: row.supplierName ?? undefined,
    lines: row.lines,
    totalCents: row.totalCents,
    date: row.date,
    createdBy: row.createdBy,
  };
}

export const purchasesRepo = {
  async record(input: { supplierId?: string; supplierName?: string; lines: PurchaseLineInput[]; by: string }): Promise<string> {
    const row = await invoke<PurchaseRustRow>("record_purchase", {
      input: {
        supplierId: input.supplierId ?? null,
        supplierName: input.supplierName ?? null,
        lines: input.lines.map((l) => ({ productId: l.productId, name: l.name, qty: l.qty, unitCostCents: l.unitCostCents })),
        createdBy: input.by,
      },
    });
    return row.id;
  },
  async listPage(filters: PurchaseFilters = {}, after?: Cursor, pageSize = 25): Promise<Page<PurchaseDoc>> {
    const [rows, cursor] = await invoke<[PurchaseRustRow[], unknown]>("list_purchases", {
      filters: { supplierId: filters.supplierId, dateFrom: filters.dateFrom, dateTo: filters.dateTo },
      after,
      pageSize,
    });
    return { rows: rows.map(toDoc), cursor };
  },
};
