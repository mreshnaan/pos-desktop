import type { TDocumentDefinitions } from "pdfmake/interfaces";
import type { BusinessSettings, InvoicingSettings } from "@/data/schemas";
import type { SaleLine } from "@/domain/sale";
import type { Cents } from "@/domain/money";

// A structural subset of SaleDoc -- every field an InvoiceTemplate actually
// reads. SaleDoc satisfies this automatically (it's a strict superset), so
// every existing call site (printService.ts) needs no changes. A quotation
// is adapted into this same shape (see shared.ts's quotationToPrintable)
// instead of templates gaining a second, parallel set of field names to
// read -- paidCents/balanceCents are optional here because a quotation has
// neither; templates must not render them when absent.
export interface PrintableSale {
  invoiceNo: string;
  type: "retail" | "wholesale";
  customerName?: string;
  lines: SaleLine[];
  subtotalCents: Cents;
  discountTotalCents: Cents;
  taxRatePct?: number;
  taxCents: Cents;
  grandTotalCents: Cents;
  paidCents?: Cents;
  balanceCents?: Cents;
  date: string;
}

export type InvoiceTemplate = (
  sale: PrintableSale,
  business: BusinessSettings,
  invoicing: InvoicingSettings,
  cashierName: string | undefined,
  documentType: "invoice" | "quotation",
) => TDocumentDefinitions;
