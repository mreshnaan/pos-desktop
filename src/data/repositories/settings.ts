import {
  businessSettingsSchema,
  invoicingSettingsSchema,
  DEFAULT_BUSINESS,
  DEFAULT_INVOICING,
  type BusinessSettings,
  type InvoicingSettings,
} from "@/data/schemas";
import { collection, db, doc, onSnapshot, parse, setDoc, type Unsubscribe } from "./helpers";

const col = collection(db, "settings");

export const settingsRepo = {
  watchBusiness(cb: (s: BusinessSettings) => void): Unsubscribe {
    return onSnapshot(doc(col, "business"), (d) =>
      cb(d.exists() ? (d.data() as BusinessSettings) : DEFAULT_BUSINESS),
    );
  },
  watchInvoicing(cb: (s: InvoicingSettings) => void): Unsubscribe {
    return onSnapshot(doc(col, "invoicing"), (d) =>
      cb(d.exists() ? (d.data() as InvoicingSettings) : DEFAULT_INVOICING),
    );
  },
  async saveBusiness(d: BusinessSettings): Promise<void> {
    await setDoc(doc(col, "business"), parse(businessSettingsSchema, d));
  },
  async saveInvoicing(d: InvoicingSettings): Promise<void> {
    await setDoc(doc(col, "invoicing"), parse(invoicingSettingsSchema, d));
  },
};
