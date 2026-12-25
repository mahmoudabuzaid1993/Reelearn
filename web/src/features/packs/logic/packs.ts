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
