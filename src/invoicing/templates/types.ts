import type { TDocumentDefinitions } from "pdfmake/interfaces";
import type { BusinessSettings, InvoicingSettings, SaleDoc } from "@/data/schemas";

export type InvoiceTemplate = (
  sale: SaleDoc,
  business: BusinessSettings,
  invoicing: InvoicingSettings,
  cashierName: string | undefined,
) => TDocumentDefinitions;
