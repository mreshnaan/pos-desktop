export function dateKey(date: Date): string {
  const yy = String(date.getFullYear() % 100).padStart(2, "0");
  const mm = String(date.getMonth() + 1).padStart(2, "0");
  const dd = String(date.getDate()).padStart(2, "0");
  return `${yy}${mm}${dd}`;
}

export function formatInvoiceNo(
  prefix: string,
  date: Date,
  deviceCode: string,
  seq: number,
): string {
  return `${prefix}-${dateKey(date)}-${deviceCode}${String(seq).padStart(3, "0")}`;
}

export function nextDeviceSeq(
  stored: { dateKey: string; seq: number } | null,
  today: string,
): { dateKey: string; seq: number } {
  if (!stored || stored.dateKey !== today) return { dateKey: today, seq: 1 };
  return { dateKey: today, seq: stored.seq + 1 };
}
