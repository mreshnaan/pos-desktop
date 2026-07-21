import {
  count,
  getAggregateFromServer,
  getDoc,
  getDocs,
  increment,
  sum,
  writeBatch,
} from "firebase/firestore";
import type { Cents, Discount } from "@/domain/money";
import { computeTotals, paymentStatus, type SaleLine } from "@/domain/sale";
import { dateKey, formatInvoiceNo, nextDeviceSeq } from "@/domain/invoiceNumber";
import {
  ledgerSchema,
  saleSchema,
  stockMovementSchema,
  type CustomerDoc,
  type SaleDoc,
} from "@/data/schemas";
import type { QueryConstraint } from "firebase/firestore";
import {
  collection,
  db,
  doc,
  fetchPage,
  nowIso,
  orderBy,
  parse,
  prefixSearch,
  query,
  snapshotToRows,
  stamp,
  serverTimestamp,
  where,
  type Cursor,
  type Page,
  type WithId,
} from "./helpers";

const col = collection(db, "sales");
const products = collection(db, "products");
const customers = collection(db, "customers");
const movements = collection(db, "stockMovements");

const SEQ_KEY = "novapos.deviceSeq";

export function nextInvoiceNo(prefix: string): string {
  const deviceCode = localStorage.getItem("novapos.deviceCode") ?? "X";
  const today = dateKey(new Date());
  const stored = JSON.parse(localStorage.getItem(SEQ_KEY) ?? "null") as {
    dateKey: string;
    seq: number;
  } | null;
  const next = nextDeviceSeq(stored, today);
  localStorage.setItem(SEQ_KEY, JSON.stringify(next));
  return formatInvoiceNo(prefix, new Date(), deviceCode, next.seq);
}

export interface CommitSaleInput {
  lines: SaleLine[];
  type: "retail" | "wholesale";
  customer?: WithId<CustomerDoc> | null;
  invoiceDiscount?: Discount | null;
  taxRatePct?: number | null;
  paidCents: Cents;
  paymentMethod: "cash" | "card" | "credit";
  cashierUid: string;
  prefix: string;
}

export const salesRepo = {
  /** One offline-safe batch: sale + stock decrements + movements + customer balance. */
  async commitSale(input: CommitSaleInput): Promise<{ id: string; invoiceNo: string }> {
    if (input.lines.length === 0) throw new Error("Cart is empty");
    if (!input.customer) throw new Error("A customer is required for every sale");
    const totals = computeTotals({
      lines: input.lines,
      invoiceDiscount: input.invoiceDiscount,
      taxRatePct: input.taxRatePct,
    });
    const paidCents = Math.min(input.paidCents, totals.grandTotalCents);
    const balanceCents = totals.grandTotalCents - paidCents;
    const invoiceNo = nextInvoiceNo(input.prefix);
    const sale = parse(saleSchema, {
      invoiceNo,
      type: input.type,
      customerId: input.customer?.id,
      customerName: input.customer?.name,
      lines: input.lines,
      invoiceDiscount: input.invoiceDiscount ?? null,
      subtotalCents: totals.subtotalCents,
      lineDiscountCents: totals.lineDiscountCents,
      invoiceDiscountCents: totals.invoiceDiscountCents,
      discountTotalCents: totals.discountTotalCents,
      taxRatePct: input.taxRatePct ?? undefined,
      taxCents: totals.taxCents,
      grandTotalCents: totals.grandTotalCents,
      currency: "LKR",
      paidCents,
      balanceCents,
      paymentMethod: input.paymentMethod,
      status: paymentStatus(totals.grandTotalCents, paidCents),
      cashierUid: input.cashierUid,
      date: nowIso(),
    } satisfies SaleDoc);

    const batch = writeBatch(db);
    const sRef = doc(col);
    batch.set(sRef, stamp(sale, true));
    for (const line of input.lines) {
      batch.update(doc(products, line.productId), {
        stockQty: increment(-line.qty),
        stockValueCents: increment(-Math.round(line.qty * line.unitCostCents)),
        updatedAt: serverTimestamp(),
      });
      batch.set(
        doc(movements),
        stamp(
          parse(stockMovementSchema, {
            productId: line.productId,
            kind: "sale",
            qtyDelta: -line.qty,
            refId: sRef.id,
            date: nowIso(),
            by: input.cashierUid,
          }),
          true,
        ),
      );
    }
    if (balanceCents > 0 && input.customer) {
      batch.update(doc(customers, input.customer.id), {
        balanceCents: increment(balanceCents),
        updatedAt: serverTimestamp(),
      });
    }
    // Ledger entry (write-time; statements are a single query, no client-side merging)
    if (input.customer) {
      batch.set(
        doc(collection(db, "ledger")),
        stamp(
          parse(ledgerSchema, {
            customerId: input.customer.id,
            kind: "sale",
            refId: sRef.id,
            label: `Invoice ${invoiceNo}`,
            amountCents: sale.grandTotalCents,
            date: sale.date,
          }),
          true,
        ),
      );
    }
    // Day summary (DB-maintained aggregates; reports read 1 small doc per day)
    const net = sale.subtotalCents - sale.discountTotalCents;
    batch.set(
      doc(collection(db, "summaries"), dateKey(new Date())),
      {
        salesCount: increment(1),
        revenueCents: increment(sale.grandTotalCents),
        netCents: increment(net),
        costCents: increment(totals.costTotalCents),
        profitCents: increment(net - totals.costTotalCents),
        discountCents: increment(sale.discountTotalCents),
        taxCents: increment(sale.taxCents),
        byCashier: {
          [input.cashierUid]: {
            count: increment(1),
            revenueCents: increment(sale.grandTotalCents),
          },
        },
        products: Object.fromEntries(
          input.lines.map((l) => [
            l.productId,
            {
              name: l.name,
              qty: increment(l.qty),
              revenueCents: increment(Math.round(l.qty * l.unitPriceCents)),
            },
          ]),
        ),
        updatedAt: serverTimestamp(),
      },
      { merge: true },
    );

    await batch.commit();
    return { id: sRef.id, invoiceNo };
  },

  async listRange(fromIso: string, toIso: string): Promise<WithId<SaleDoc>[]> {
    const snap = await getDocs(
      query(col, where("date", ">=", fromIso), where("date", "<=", toIso), orderBy("date", "desc")),
    );
    return snapshotToRows<SaleDoc>(snap);
  },
  listPage(filters: SaleFilters = {}, after?: Cursor, pageSize = 25): Promise<Page<SaleDoc>> {
    const cs: QueryConstraint[] = [];
    if (filters.status) cs.push(where("status", "==", filters.status));
    if (filters.customerId) cs.push(where("customerId", "==", filters.customerId));
    if (filters.cashierUid) cs.push(where("cashierUid", "==", filters.cashierUid));
    if (filters.dateFrom) cs.push(where("date", ">=", filters.dateFrom));
    if (filters.dateTo) cs.push(where("date", "<=", filters.dateTo));
    cs.push(orderBy("date", "desc"));
    return fetchPage<SaleDoc>(col, cs, after, pageSize);
  },
  /** Invoice-number prefix search, e.g. "INV-2607" — server-side.
   * `cashierUid` MUST be passed for non-admin callers: the `sales` read rule only allows a
   * collection query when it carries a `cashierUid == self` equality filter (Firestore can't
   * otherwise prove every possible match is readable), so an unscoped search from a cashier
   * session gets rejected outright with permission-denied. */
  searchByInvoiceNo(prefix: string, max = 10, cashierUid?: string) {
    const extra = cashierUid ? [where("cashierUid", "==", cashierUid)] : [];
    return prefixSearch<SaleDoc>(col, "invoiceNo", prefix, max, extra);
  },
  /**
   * Cheap single-aggregate-read count+revenue for one cashier's sales in a date range —
   * same pattern as productsRepo.getTotalStockValue()/customersRepo.getTotalDues(), never a
   * capped client-side page + reduce (which silently undercounts past the page size).
   */
  async getMySalesTotal(
    cashierUid: string,
    dateFrom: string,
    dateTo: string,
  ): Promise<{ count: number; revenueCents: number }> {
    const snap = await getAggregateFromServer(
      query(
        col,
        where("cashierUid", "==", cashierUid),
        where("date", ">=", dateFrom),
        where("date", "<=", dateTo),
      ),
      { count: count(), revenueCents: sum("grandTotalCents") },
    );
    return { count: snap.data().count, revenueCents: snap.data().revenueCents };
  },
  async get(id: string): Promise<WithId<SaleDoc> | null> {
    const d = await getDoc(doc(col, id));
    return d.exists() ? { id: d.id, ...(d.data() as SaleDoc) } : null;
  },
};

export interface SaleFilters {
  status?: "paid" | "partial" | "credit";
  customerId?: string;
  cashierUid?: string;
  dateFrom?: string; // ISO
  dateTo?: string; // ISO
}
