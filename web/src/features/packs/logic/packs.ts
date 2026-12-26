import type { Pack } from "@/lib/api/types";

/** The Arabic name in the Arabic console when the pack has one. */
export function packName(pack: { name: string; name_ar?: string | null }, locale: string): string {
  return locale === "ar" && pack.name_ar ? pack.name_ar : pack.name;
}

export function packTone(status: Pack["status"]): "mint" | "neutral" | "outline" {
  return status === "published" ? "mint" : status === "retired" ? "outline" : "neutral";
}

/** The status the main action moves a pack to: drafts and retired packs publish, published packs retire. */
export function nextPackStatus(status: Pack["status"]): "published" | "retired" {
  return status === "published" ? "retired" : "published";
}

export function toggleId(ids: readonly string[], id: string, on: boolean): string[] {
  return on ? [...new Set([...ids, id])] : ids.filter((x) => x !== id);
}

/** Halalas as riyals with two decimals, in the console's language. Western digits, as elsewhere in the console. */
export function formatMoney(halalas: number, currency: string, locale: string): string {
  return new Intl.NumberFormat(locale === "ar" ? "ar-SA-u-nu-latn" : "en-GB", { style: "currency", currency, currencyDisplay: "code", minimumFractionDigits: 2, maximumFractionDigits: 2 }).format(halalas / 100);
}

/** What the company can do with a pack right now. */
export type PackState = "installed" | "install" | "ordered" | "buy";

export function packState(pack: { installed_at?: string | null; entitled: boolean; order?: { status: string } | null }): PackState {
  if (pack.installed_at) return "installed";
  if (pack.entitled) return "install";
  return pack.order?.status === "pending" ? "ordered" : "buy";
}

export function orderTone(status: string): "mint" | "neutral" | "outline" {
  return status === "paid" ? "mint" : status === "pending" ? "neutral" : "outline";
}

/** A price typed in riyals as halalas: 0 is free, otherwise at least one riyal. Null when it is neither. */
export function parsePrice(input: string): number | null {
  const raw = input.trim().replace(",", ".");
  if (raw === "") return 0;
  if (!/^\d+(\.\d{1,2})?$/.test(raw)) return null;
  const halalas = Math.round(Number(raw) * 100);
  return halalas === 0 || (halalas >= 100 && halalas <= 100_000_000) ? halalas : null;
}

/** Halalas as the plain riyal figure a price field shows: 100000 is "1000", 1250 is "12.5". */
export function priceInput(halalas: number): string {
  return halalas === 0 ? "" : String(halalas / 100);
}
