export {};
declare global {
  interface Window {
    novapos?: { printReceipt(html: string): Promise<void> };
  }
}
