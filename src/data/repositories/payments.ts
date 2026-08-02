import { invoke } from "@tauri-apps/api/core";

export const paymentsRepo = {
  // `input.saleId` is accepted but deliberately NOT forwarded to
  // receive_payment below: the Rust command has no sale_id parameter, since
  // nothing calls receive() with a saleId yet.
  async receive(input: {
    customerId: string;
    amountCents: number;
    method: "cash" | "card";
    by: string;
    saleId?: string;
  }): Promise<void> {
    await invoke<void>("receive_payment", {
      customerId: input.customerId,
      amountCents: input.amountCents,
      method: input.method,
      receivedBy: input.by,
    });
  },
};
