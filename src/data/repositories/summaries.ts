// summaries.ts — day docs keyed by YYMMDD; a date range reads ≤ range-length small docs
import { documentId, getDocs } from "firebase/firestore";
import type { DailySummaryDoc } from "@/data/schemas";
import { collection, db, orderBy, query, snapshotToRows, where, type WithId } from "./helpers";

const col = collection(db, "summaries");

export const summariesRepo = {
  async getRange(fromKey: string, toKey: string): Promise<WithId<DailySummaryDoc>[]> {
    const snap = await getDocs(
      query(
        col,
        where(documentId(), ">=", fromKey),
        where(documentId(), "<=", toKey),
        orderBy(documentId()),
      ),
    );
    return snapshotToRows<DailySummaryDoc>(snap);
  },
};
