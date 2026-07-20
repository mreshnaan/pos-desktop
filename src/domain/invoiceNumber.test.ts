import { describe, expect, it } from "vitest";
import { dateKey, formatInvoiceNo, nextDeviceSeq } from "./invoiceNumber";

describe("invoice numbering", () => {
  const d = new Date(2026, 6, 20); // 20 Jul 2026
  it("formats YYMMDD + deviceCode + padded seq", () => {
    expect(dateKey(d)).toBe("260720");
    expect(formatInvoiceNo("INV", d, "A", 14)).toBe("INV-260720-A014");
    expect(formatInvoiceNo("INV", d, "B", 1234)).toBe("INV-260720-B1234"); // grows past 3 digits
  });
  it("increments within the same day and resets on a new day", () => {
    expect(nextDeviceSeq(null, "260720")).toEqual({ dateKey: "260720", seq: 1 });
    expect(nextDeviceSeq({ dateKey: "260720", seq: 14 }, "260720")).toEqual({
      dateKey: "260720",
      seq: 15,
    });
    expect(nextDeviceSeq({ dateKey: "260719", seq: 99 }, "260720")).toEqual({
      dateKey: "260720",
      seq: 1,
    });
  });
});
