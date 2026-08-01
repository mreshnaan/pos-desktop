import { invoke } from "@tauri-apps/api/core";
import type { Discount } from "@/domain/money";
import { dateKey, formatInvoiceNo, nextDeviceSeq } from "@/domain/invoiceNumber";
import { computeTotals, type SaleLine } from "@/domain/sale";
import type { CustomerDoc, SaleDoc } from "@/data/schemas";
import type { Cursor, Page, WithId } from "@/data/repositories/helpers";

const SEQ_KEY = "novapos.deviceSeq";

// Byte-for-byte the same logic as the real (Firestore-backed) sales.ts's
// nextInvoiceNo -- it's pure localStorage + domain logic with no Firestore
// dependency, but it isn't exported from a shared non-Firestore module, so
// it's duplicated here rather than imported across the Firestore/Tauri
// boundary this whole architecture keeps separate.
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
  paidCents: number;
  paymentMethod: "cash" | "card" | "credit";
  cashierUid: string;
  prefix: string;
}

interface SaleRustRow {
  id: string;
  invoiceNo: string;
  type: "retail" | "wholesale";
  customerId: string | null;
  customerName: string | null;
  invoiceDiscountKind: "percent" | "fixed" | null;
  invoiceDiscountValue: number | null;
  subtotalCents: number;
  lineDiscountCents: number;
  invoiceDiscountCents: number;
  discountTotalCents: number;
  taxRatePct: number | null;
  taxCents: number;
  grandTotalCents: number;
  paidCents: number;
  balanceCents: number;
  paymentMethod: "cash" | "card" | "credit";
  status: "paid" | "partial" | "credit";
  cashierId: string;
  date: string;
  lines: {
    productId: string;
    name: string;
    qty: number;
    unitPriceCents: number;
    unitCostCents: number;
    discountKind: "percent" | "fixed" | null;
    discountValue: number | null;
  }[];
}

function toDoc(row: SaleRustRow): WithId<SaleDoc> {
  return {
    id: row.id,
    invoiceNo: row.invoiceNo,
    type: row.type,
    customerId: row.customerId ?? undefined,
    customerName: row.customerName ?? undefined,
    lines: row.lines.map((l) => ({
      productId: l.productId,
      name: l.name,
      qty: l.qty,
      unitPriceCents: l.unitPriceCents,
      unitCostCents: l.unitCostCents,
      discount: l.discountKind ? { kind: l.discountKind, value: l.discountValue! } : null,
    })),
    invoiceDiscount: row.invoiceDiscountKind
      ? { kind: row.invoiceDiscountKind, value: row.invoiceDiscountValue! }
      : null,
    subtotalCents: row.subtotalCents,
    lineDiscountCents: row.lineDiscountCents,
    invoiceDiscountCents: row.invoiceDiscountCents,
    discountTotalCents: row.discountTotalCents,
    taxRatePct: row.taxRatePct ?? undefined,
    taxCents: row.taxCents,
    grandTotalCents: row.grandTotalCents,
    currency: "LKR",
    paidCents: row.paidCents,
    balanceCents: row.balanceCents,
    paymentMethod: row.paymentMethod,
    status: row.status,
    cashierUid: row.cashierId,
    date: row.date,
  };
}

export interface SaleFilters {
  status?: "paid" | "partial" | "credit";
  customerId?: string;
  cashierUid?: string;
  dateFrom?: string;
  dateTo?: string;
}

export const salesRepo = {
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

    const row = await invoke<SaleRustRow>("commit_sale", {
      input: {
        invoiceNo,
        type: input.type,
        customerId: input.customer.id,
        customerName: input.customer.name,
        lines: input.lines.map((l) => ({
          productId: l.productId,
          name: l.name,
          qty: l.qty,
          unitPriceCents: l.unitPriceCents,
          unitCostCents: l.unitCostCents,
          discountKind: l.discount?.kind ?? null,
          discountValue: l.discount?.value ?? null,
        })),
        invoiceDiscountKind: input.invoiceDiscount?.kind ?? null,
        invoiceDiscountValue: input.invoiceDiscount?.value ?? null,
        subtotalCents: totals.subtotalCents,
        lineDiscountCents: totals.lineDiscountCents,
        invoiceDiscountCents: totals.invoiceDiscountCents,
        discountTotalCents: totals.discountTotalCents,
        taxRatePct: input.taxRatePct ?? null,
        taxCents: totals.taxCents,
        grandTotalCents: totals.grandTotalCents,
        paidCents,
        balanceCents,
        paymentMethod: input.paymentMethod,
        status: balanceCents === 0 ? "paid" : paidCents > 0 ? "partial" : "credit",
        cashierId: input.cashierUid,
      },
    });
    return { id: row.id, invoiceNo: row.invoiceNo };
  },

  async listPage(filters: SaleFilters = {}, after?: Cursor, pageSize = 25): Promise<Page<SaleDoc>> {
    const [rows, cursor] = await invoke<[SaleRustRow[], unknown]>("list_sales", {
      filters: {
        status: filters.status,
        customerId: filters.customerId,
        cashierId: filters.cashierUid,
        dateFrom: filters.dateFrom,
        dateTo: filters.dateTo,
      },
      after,
      pageSize,
    });
    return { rows: rows.map(toDoc), cursor };
  },

  async searchByInvoiceNo(prefix: string, max = 10, cashierUid?: string): Promise<WithId<SaleDoc>[]> {
    const rows = await invoke<SaleRustRow[]>("search_sales_by_invoice_no", {
      prefix,
      max,
      cashierId: cashierUid,
    });
    return rows.map(toDoc);
  },

  async get(id: string): Promise<WithId<SaleDoc> | null> {
    const row = await invoke<SaleRustRow | null>("get_sale", { id });
    return row ? toDoc(row) : null;
  },

  async getMySalesTotal(
    cashierUid: string,
    dateFrom: string,
    dateTo: string,
  ): Promise<{ count: number; revenueCents: number }> {
    const [count, revenueCents] = await invoke<[number, number]>("get_my_sales_total", {
      cashierId: cashierUid,
      dateFrom,
      dateTo,
    });
    return { count, revenueCents };
  },
};
