// ledger.ts — single-query customer statement, paginated
import type { LedgerDoc } from "@/data/schemas";
import { collection, db, fetchPage, orderBy, where, type Cursor, type Page } from "./helpers";

const col = collection(db, "ledger");

export const ledgerRepo = {
  listForCustomer(customerId: string, after?: Cursor, pageSize = 25): Promise<Page<LedgerDoc>> {
    return fetchPage<LedgerDoc>(
      col,
      [where("customerId", "==", customerId), orderBy("date", "desc")],
      after,
      pageSize,
    );
  },
};
