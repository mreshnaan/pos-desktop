import type { InvoiceTemplate } from "./types";
import { classic } from "./classic";
import { modern } from "./modern";
import { formal } from "./formal";

export const TEMPLATES: Record<"classic" | "modern" | "formal", InvoiceTemplate> = { classic, modern, formal };
export type TemplateId = keyof typeof TEMPLATES;
