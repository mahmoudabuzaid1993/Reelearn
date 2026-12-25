import type { Series, SeriesReel } from "@/lib/api/types";

export const MAX_SERIES_REELS = 30;
export const MIN_PUBLISHED_REELS = 2;

/** Move the item at `index` one place up (-1) or down (+1). Out-of-range moves return the same order. */
export function move<T>(items: readonly T[], index: number, direction: -1 | 1): T[] {
  const target = index + direction;
  const next = [...items];
  if (index < 0 || index >= next.length || target < 0 || target >= next.length) return next;
  [next[index], next[target]] = [next[target]!, next[index]!];
  return next;
}

/** Append new reels, each once, in the order picked. */
export function addReels(current: readonly string[], added: readonly string[]): string[] {
  const next = [...current];
  added.forEach((id) => {
    if (!next.includes(id)) next.push(id);
  });
  return next;
}

export function roomLeft(current: readonly string[]): number {
  return Math.max(0, MAX_SERIES_REELS - current.length);
}

export function publishedCount(reels: readonly Pick<SeriesReel, "status">[]): number {
  return reels.filter((r) => r.status === "published").length;
}

/** Learners see only published reels, and one reel is not a series. */
export function canPublishSeries(series: Pick<Series, "published_count">): boolean {
  return series.published_count >= MIN_PUBLISHED_REELS;
}

export function seriesTone(status: Series["status"]): "mint" | "neutral" | "outline" {
  return status === "published" ? "mint" : status === "archived" ? "outline" : "neutral";
}
