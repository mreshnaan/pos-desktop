import type { InvoiceTemplate } from "./types";
import { template1 } from "./template1";
import { template2 } from "./template2";
import { template3 } from "./template3";
import { template4 } from "./template4";

export const TEMPLATES: Record<string, InvoiceTemplate> = { template1, template2, template3, template4 };
export type TemplateId = keyof typeof TEMPLATES;
