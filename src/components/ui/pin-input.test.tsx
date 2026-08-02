import { useState } from "react";
import { describe, expect, it } from "vitest";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { Label } from "@/components/ui/label";
import { PinInput } from "./pin-input";

function Wrapper() {
  const [value, setValue] = useState("");
  return (
    <div>
      <Label htmlFor="pin">PIN</Label>
      <PinInput id="pin" value={value} onChange={setValue} />
    </div>
  );
}

describe("PinInput", () => {
  it("accepts up to 4 digits typed into the underlying input", async () => {
    render(<Wrapper />);
    const user = userEvent.setup();
    const input = screen.getByLabelText("PIN");

    await user.type(input, "42");

    expect(input).toHaveValue("42");
  });

  it("strips non-digit characters as they're typed", async () => {
    render(<Wrapper />);
    const user = userEvent.setup();
    const input = screen.getByLabelText("PIN");

    await user.type(input, "4a2b");

    expect(input).toHaveValue("42");
  });

  it("truncates input at 4 digits", async () => {
    render(<Wrapper />);
    const user = userEvent.setup();
    const input = screen.getByLabelText("PIN");

    await user.type(input, "123456");

    expect(input).toHaveValue("1234");
  });
});
