import { invoke } from "@tauri-apps/api/core";
import { supplierSchema, type SupplierDoc } from "@/data/schemas";
import type { Cursor, Page, WithId } from "@/data/repositories/helpers";

interface SupplierRustRow {
  id: string;
  name: string;
  phone: string | null;
  address: string | null;
  active: boolean;
  updatedAt: string;
}

function toDoc(row: SupplierRustRow): WithId<SupplierDoc> {
  return {
    id: row.id,
    name: row.name,
    nameLower: row.name.toLowerCase(),
    phone: row.phone ?? undefined,
    address: row.address ?? undefined,
    active: row.active,
  };
}

export const suppliersRepo = {
  async listPage(after?: Cursor, pageSize = 25): Promise<Page<SupplierDoc>> {
    const [rows, cursor] = await invoke<[SupplierRustRow[], unknown]>("list_suppliers", { after, pageSize });
    return { rows: rows.map(toDoc), cursor };
  },
  async searchByName(prefix: string, max = 10): Promise<WithId<SupplierDoc>[]> {
    const rows = await invoke<SupplierRustRow[]>("search_suppliers_by_name", { prefix, max });
    return rows.map(toDoc);
  },
  async save(id: string | null, data: SupplierDoc): Promise<string> {
    const clean = supplierSchema.parse({ ...data, nameLower: data.name.toLowerCase() });
    if (id) {
      const row = await invoke<SupplierRustRow>("update_supplier", {
        id, name: clean.name, phone: clean.phone, address: clean.address, active: clean.active,
      });
      return row.id;
    }
    const row = await invoke<SupplierRustRow>("create_supplier", { name: clean.name, phone: clean.phone, address: clean.address });
    return row.id;
  },
  async deactivate(id: string): Promise<void> {
    await invoke<void>("deactivate_supplier", { id });
  },
};
