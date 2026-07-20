import type { TDocumentDefinitions } from "pdfmake/interfaces";
import type { BusinessSettings, SaleDoc } from "@/data/schemas";

export type InvoiceTemplate = (sale: SaleDoc, business: BusinessSettings) => TDocumentDefinitions;
