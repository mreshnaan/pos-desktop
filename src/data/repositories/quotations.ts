import { invoke } from "@tauri-apps/api/core";
import type { Discount } from "@/domain/money";
import { dateKey, formatInvoiceNo, nextDeviceSeq } from "@/domain/invoiceNumber";
import { computeTotals, type SaleLine } from "@/domain/sale";
import type { CustomerDoc, QuotationDoc } from "@/data/schemas";
import type { Cursor, Page, WithId } from "./helpers";

const SEQ_KEY = "novapos.deviceSeqQuote";

export function nextQuoteNo(prefix: string): string {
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

// SaleLine minus unitCostCents -- a quotation tracks no cost/profit data, so
// nothing upstream (the form, Task 7) should have to fabricate one just to
// satisfy SaleLine's shape.
export type QuotationLineInput = Omit<SaleLine, "unitCostCents">;

export interface CreateQuotationInput {
  lines: QuotationLineInput[];
  type: "retail" | "wholesale";
  customer?: WithId<CustomerDoc> | null;
  invoiceDiscount?: Discount | null;
  taxRatePct?: number | null;
  expiresAt: string;
  createdBy: string;
  prefix: string;
}

interface QuotationRustRow {
  id: string;
  quoteNo: string;
  type: "retail" | "wholesale";
  customerId: string | null;
  customerName: string | null;
  subtotalCents: number;
  lineDiscountCents: number;
  invoiceDiscountCents: number;
  discountTotalCents: number;
  taxRatePct: number | null;
  taxCents: number;
  grandTotalCents: number;
  status: "open" | "converted";
  expiresAt: string;
  convertedSaleId: string | null;
  createdBy: string;
  date: string;
  lines: {
    productId: string;
    name: string;
    qty: number;
    unitPriceCents: number;
    discountKind: "percent" | "fixed" | null;
    discountValue: number | null;
  }[];
}

function toDoc(row: QuotationRustRow): WithId<QuotationDoc> {
  return {
    id: row.id,
    quoteNo: row.quoteNo,
    type: row.type,
    customerId: row.customerId ?? undefined,
    customerName: row.customerName ?? undefined,
    lines: row.lines.map((l) => ({
      productId: l.productId,
      name: l.name,
      qty: l.qty,
      unitPriceCents: l.unitPriceCents,
      discount: l.discountKind ? { kind: l.discountKind, value: l.discountValue! } : null,
    })),
    subtotalCents: row.subtotalCents,
    lineDiscountCents: row.lineDiscountCents,
    invoiceDiscountCents: row.invoiceDiscountCents,
    discountTotalCents: row.discountTotalCents,
    taxRatePct: row.taxRatePct ?? undefined,
    taxCents: row.taxCents,
    grandTotalCents: row.grandTotalCents,
    status: row.status,
    expiresAt: row.expiresAt,
    convertedSaleId: row.convertedSaleId ?? undefined,
    createdBy: row.createdBy,
    date: row.date,
  };
}

export interface QuotationFilters {
  status?: "open" | "converted";
  customerId?: string;
}

export const quotationsRepo = {
  async create(input: CreateQuotationInput): Promise<{ id: string; quoteNo: string }> {
    if (input.lines.length === 0) throw new Error("Quote is empty");
    // computeTotals only reads unitCostCents for costTotalCents/profitCents,
    // both discarded below (destructured out) -- quotations don't track
    // cost, so 0 is a safe filler that never reaches subtotalCents/taxCents/
    // grandTotalCents, the only fields this function actually uses.
    const totals = computeTotals({
      lines: input.lines.map((l) => ({ ...l, unitCostCents: 0 })),
      invoiceDiscount: input.invoiceDiscount,
      taxRatePct: input.taxRatePct,
    });
    const quoteNo = nextQuoteNo(input.prefix);

    const row = await invoke<QuotationRustRow>("create_quotation", {
      input: {
        quoteNo,
        customerId: input.customer?.id ?? null,
        customerName: input.customer?.name ?? null,
        type: input.type,
        lines: input.lines.map((l) => ({
          productId: l.productId,
          name: l.name,
          qty: l.qty,
          unitPriceCents: l.unitPriceCents,
          discountKind: l.discount?.kind ?? null,
          discountValue: l.discount?.value ?? null,
        })),
        subtotalCents: totals.subtotalCents,
        lineDiscountCents: totals.lineDiscountCents,
        invoiceDiscountCents: totals.invoiceDiscountCents,
        discountTotalCents: totals.discountTotalCents,
        taxRatePct: input.taxRatePct ?? null,
        taxCents: totals.taxCents,
        grandTotalCents: totals.grandTotalCents,
        expiresAt: input.expiresAt,
        createdBy: input.createdBy,
      },
    });
    return { id: row.id, quoteNo: row.quoteNo };
  },

  async listPage(filters: QuotationFilters = {}, after?: Cursor, pageSize = 25): Promise<Page<QuotationDoc>> {
    const [rows, cursor] = await invoke<[QuotationRustRow[], unknown]>("list_quotations", {
      filters: { status: filters.status, customerId: filters.customerId },
      after,
      pageSize,
    });
    return { rows: rows.map(toDoc), cursor };
  },

  async searchByQuoteNo(prefix: string, max = 10): Promise<WithId<QuotationDoc>[]> {
    const rows = await invoke<QuotationRustRow[]>("search_quotations_by_quote_no", { prefix, max });
    return rows.map(toDoc);
  },

  async get(id: string): Promise<WithId<QuotationDoc> | null> {
    const row = await invoke<QuotationRustRow | null>("get_quotation", { id });
    return row ? toDoc(row) : null;
  },

  async convertToSale(quotationId: string, saleId: string): Promise<void> {
    await invoke<void>("convert_quotation_to_sale", { quotationId, saleId });
  },
};
