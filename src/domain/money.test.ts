import { describe, expect, it } from "vitest";
import { LKR, assertCents, discountAmount, formatMoney, percentOf, toCents } from "./money";

describe("money", () => {
  it("formats cents as LKR", () => {
    expect(formatMoney(125050)).toBe("Rs 1,250.50");
    expect(formatMoney(0)).toBe("Rs 0.00");
    expect(formatMoney(-500)).toBe("-Rs 5.00");
    expect(formatMoney(100000000)).toBe("Rs 1,000,000.00");
  });
  it("parses major units to cents", () => {
    expect(toCents("1250.50")).toBe(125050);
    expect(toCents("1,250.50")).toBe(125050);
    expect(toCents(10)).toBe(1000);
    expect(toCents("0.005")).toBe(1); // rounds
    expect(() => toCents("abc")).toThrow();
  });
  it("rejects non-integer cents", () => {
    expect(() => assertCents(10.5)).toThrow();
    expect(() => formatMoney(10.5 as never)).toThrow();
  });
  it("percentOf rounds half away from zero", () => {
    expect(percentOf(1000, 10)).toBe(100);
    expect(percentOf(105, 10)).toBe(11); // 10.5 -> 11
    expect(percentOf(333, 33.33)).toBe(111);
  });
  it("discountAmount percent / fixed / clamp / null", () => {
    expect(discountAmount(1000, { kind: "percent", value: 10 })).toBe(100);
    expect(discountAmount(1000, { kind: "fixed", value: 250 })).toBe(250);
    expect(discountAmount(1000, { kind: "fixed", value: 5000 })).toBe(1000); // clamp high
    expect(discountAmount(1000, { kind: "percent", value: 150 })).toBe(1000);
    expect(discountAmount(1000, { kind: "fixed", value: -50 })).toBe(0); // clamp low
    expect(discountAmount(1000, null)).toBe(0);
    expect(discountAmount(1000)).toBe(0);
  });
  it("LKR currency info", () => {
    expect(LKR).toEqual({ code: "LKR", symbol: "Rs", decimals: 2 });
  });
});
