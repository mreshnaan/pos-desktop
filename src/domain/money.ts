export type Cents = number;

export interface CurrencyInfo {
  code: string;
  symbol: string;
  decimals: number;
}

export const LKR: CurrencyInfo = { code: "LKR", symbol: "Rs", decimals: 2 };

export interface Discount {
  kind: "percent" | "fixed";
  value: number; // percent: 0-100, fixed: Cents
}

export function assertCents(v: number): void {
  if (!Number.isInteger(v)) throw new Error(`Money must be integer cents, got ${v}`);
}

export function toCents(major: string | number, c: CurrencyInfo = LKR): Cents {
  const n = typeof major === "string" ? Number(major.replace(/,/g, "")) : major;
  if (!Number.isFinite(n)) throw new Error(`Not a money value: ${major}`);
  return roundHalfAway(n * 10 ** c.decimals);
}

export function formatMoney(cents: Cents, c: CurrencyInfo = LKR): string {
  assertCents(cents);
  const sign = cents < 0 ? "-" : "";
  const abs = Math.abs(cents);
  const factor = 10 ** c.decimals;
  const major = Math.floor(abs / factor).toLocaleString("en-US");
  const minor = String(abs % factor).padStart(c.decimals, "0");
  return `${sign}${c.symbol} ${major}.${minor}`;
}

function roundHalfAway(n: number): number {
  return Math.sign(n) * Math.round(Math.abs(n));
}

export function percentOf(cents: Cents, pct: number): Cents {
  assertCents(cents);
  return roundHalfAway((cents * pct) / 100);
}

export function discountAmount(base: Cents, d?: Discount | null): Cents {
  assertCents(base);
  if (!d) return 0;
  const raw = d.kind === "percent" ? percentOf(base, d.value) : roundHalfAway(d.value);
  return Math.min(Math.max(raw, 0), base);
}
