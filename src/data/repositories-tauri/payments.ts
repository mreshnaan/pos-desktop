import { invoke } from "@tauri-apps/api/core";

export const paymentsRepo = {
  // `input.saleId` is accepted here, matching the real (Firestore-backed)
  // paymentsRepo.receive's signature exactly, but it is deliberately NOT
  // forwarded to receive_payment below: the Rust command has no sale_id
  // parameter in this phase (nothing calls receive() with a saleId until
  // Sales/POS exists in a later phase). Forwarding an unused field would
  // require a Rust parameter with no current caller; omitting it keeps this
  // phase's implementation honest about what it actually does while still
  // accepting the same TS input shape real feature code may eventually pass.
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
