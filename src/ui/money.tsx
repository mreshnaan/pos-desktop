import { forwardRef } from "react";
import { formatMoney, toCents, type Cents } from "@/domain/money";
import { Input } from "@/components/ui/input";

export function MoneyText({ cents }: { cents: Cents }) {
  return <span className="tabular-nums">{formatMoney(cents)}</span>;
}

/** Edits in rupees ("1250.50"), reports integer cents via onCents. */
export const MoneyInput = forwardRef<
  HTMLInputElement,
  {
    valueCents: number;
    onCents: (c: Cents) => void;
    id?: string;
    disabled?: boolean;
  }
>(function MoneyInput({ valueCents, onCents, ...rest }, ref) {
  return (
    <Input
      ref={ref}
      inputMode="decimal"
      defaultValue={valueCents ? (valueCents / 100).toFixed(2) : ""}
      onChange={(e) => {
        try {
          onCents(toCents(e.target.value || "0"));
        } catch {
          /* keep last valid */
        }
      }}
      {...rest}
    />
  );
});
