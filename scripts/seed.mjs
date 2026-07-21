// Seeds the Auth + Firestore emulators with users and sample data via REST.
const AUTH = "http://127.0.0.1:9099";
const FS = "http://127.0.0.1:8080";
const PROJECT = "novapos-app";

async function createUser(email, password) {
  const r = await fetch(`${AUTH}/identitytoolkit.googleapis.com/v1/accounts:signUp?key=demo`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ email, password, returnSecureToken: true }),
  });
  const j = await r.json();
  if (!j.localId) throw new Error(`seed user failed: ${JSON.stringify(j)}`);
  return j.localId;
}

function fsValue(v) {
  if (typeof v === "string") return { stringValue: v };
  if (typeof v === "boolean") return { booleanValue: v };
  if (Number.isInteger(v)) return { integerValue: String(v) };
  if (typeof v === "number") return { doubleValue: v };
  throw new Error(`unsupported ${typeof v}`);
}

async function setDoc(path, data) {
  const fields = Object.fromEntries(Object.entries(data).map(([k, v]) => [k, fsValue(v)]));
  const r = await fetch(`${FS}/v1/projects/${PROJECT}/databases/(default)/documents/${path}`, {
    method: "PATCH",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ fields }),
  });
  if (!r.ok) throw new Error(`setDoc ${path}: ${await r.text()}`);
}

const adminUid = await createUser("admin@novapos.test", "admin123");
const cashierUid = await createUser("cashier@novapos.test", "cashier123");
await setDoc(`users/${adminUid}`, { name: "Admin", role: "admin", active: true });
await setDoc(`users/${cashierUid}`, { name: "Cashier", role: "cashier", active: true });
await setDoc("categories/cat-grocery", { name: "Grocery", sortOrder: 1, active: true });
await setDoc("categories/cat-drinks", { name: "Drinks", sortOrder: 2, active: true });
await setDoc("products/prod-rice", {
  name: "Rice 5kg",
  nameLower: "rice 5kg",
  sku: "1000001",
  categoryId: "cat-grocery",
  unit: "pcs",
  costPriceCents: 90000,
  retailPriceCents: 110000,
  wholesalePriceCents: 100000,
  currency: "LKR",
  stockQty: 50,
  lowStockThreshold: 10,
  stockValueCents: 50 * 90000,
  active: true,
});
await setDoc("products/prod-cola", {
  name: "Cola 1L",
  nameLower: "cola 1l",
  sku: "1000002",
  categoryId: "cat-drinks",
  unit: "pcs",
  costPriceCents: 20000,
  retailPriceCents: 28000,
  wholesalePriceCents: 25000,
  currency: "LKR",
  stockQty: 100,
  lowStockThreshold: 20,
  stockValueCents: 100 * 20000,
  active: true,
});
await setDoc("customers/cust-kamal", {
  name: "Kamal Stores",
  nameLower: "kamal stores",
  phone: "0771234567",
  type: "wholesale",
  balanceCents: 0,
  active: true,
});
await setDoc("customers/cust-walkin", {
  name: "Walk-in Retail",
  nameLower: "walk-in retail",
  phone: "0770000000",
  type: "retail",
  balanceCents: 0,
  active: true,
});
await setDoc("settings/business", { name: "Nova Mart", address: "Colombo", phone: "011-1234567" });
await setDoc("settings/invoicing", {
  template: "classic",
  prefix: "INV",
  taxEnabled: false,
  taxRatePct: 0,
  currency: "LKR",
});
console.log("Seeded:", { adminUid, cashierUid });
