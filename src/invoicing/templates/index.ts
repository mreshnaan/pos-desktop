import type { InvoiceTemplate } from "./types";
import { classic } from "./classic";
import { modern } from "./modern";

export const TEMPLATES: Record<"classic" | "modern", InvoiceTemplate> = { classic, modern };
export type TemplateId = keyof typeof TEMPLATES;
