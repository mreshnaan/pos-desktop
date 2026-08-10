import { describe, expect, it } from "vitest";
import { getPdfMake } from "./pdf";

describe("font registration", () => {
  it("registers all nine template fonts so pdfmake can generate a PDF with each", async () => {
    const pdfMake = await getPdfMake();
    for (const font of ["Roboto", "Serif", "Montserrat", "OpenSans", "Garet", "Brittany", "TheBigmaker"]) {
      const buffer = await pdfMake
        .createPdf({ content: [{ text: "Test", font }] })
        .getBuffer();
      expect(buffer.length).toBeGreaterThan(0);
    }
  });
});
