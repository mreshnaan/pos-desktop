import { invoke } from "@tauri-apps/api/core";
import type { LedgerDoc } from "@/data/schemas";
import type { Page } from "@/data/repositories/helpers";

interface LedgerRustRow {
  id: string;
  customerId: string;
  kind: "sale" | "payment";
  refId: string;
  label: string;
  amountCents: number;
  date: string;
}

export const ledgerRepo = {
  async listForCustomer(customerId: string, after?: unknown, pageSize = 25): Promise<Page<LedgerDoc>> {
    const [rows, cursor] = await invoke<[LedgerRustRow[], unknown]>("list_ledger_for_customer", {
      customerId,
      after,
      pageSize,
    });
    return {
      rows: rows.map((row) => ({
        id: row.id,
        customerId: row.customerId,
        kind: row.kind,
        refId: row.refId,
        label: row.label,
        amountCents: row.amountCents,
        date: row.date,
      })),
      cursor,
    };
  },
};
