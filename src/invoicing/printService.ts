import type { BusinessSettings, SaleDoc } from "@/data/schemas";
import { downloadPdf, openPdf } from "./pdf";
import { TEMPLATES, type TemplateId } from "./templates";

export function downloadInvoicePdf(
  sale: SaleDoc,
  business: BusinessSettings,
  template: TemplateId,
): void {
  downloadPdf(TEMPLATES[template](sale, business), `${sale.invoiceNo}.pdf`);
}
export function printInvoicePdf(
  sale: SaleDoc,
  business: BusinessSettings,
  template: TemplateId,
): void {
  openPdf(TEMPLATES[template](sale, business));
}
