import { describe, expect, it } from "vitest";
import { addReels, canPublishSeries, MAX_SERIES_REELS, move, publishedCount, roomLeft, seriesTone } from "../series";

describe("series order", () => {
  it("moves a reel up or down one place", () => {
    expect(move(["a", "b", "c"], 1, -1)).toEqual(["b", "a", "c"]);
    expect(move(["a", "b", "c"], 1, 1)).toEqual(["a", "c", "b"]);
  });

  it("leaves the order alone at the ends and for unknown positions", () => {
    const order = ["a", "b", "c"];
    expect(move(order, 0, -1)).toEqual(order);
    expect(move(order, 2, 1)).toEqual(order);
    expect(move(order, 7, -1)).toEqual(order);
    expect(move(order, 0, -1)).not.toBe(order);
  });

  it("appends picked reels once, keeping the existing order", () => {
    expect(addReels(["a", "b"], ["c", "a", "d", "c"])).toEqual(["a", "b", "c", "d"]);
  });

  it("counts the room left under the limit", () => {
    expect(roomLeft([])).toBe(MAX_SERIES_REELS);
    expect(roomLeft(Array.from({ length: 29 }, (_, i) => String(i)))).toBe(1);
    expect(roomLeft(Array.from({ length: 31 }, (_, i) => String(i)))).toBe(0);
  });
});

describe("series publishing", () => {
  it("needs two published reels", () => {
    expect(canPublishSeries({ published_count: 1 })).toBe(false);
    expect(canPublishSeries({ published_count: 2 })).toBe(true);
    expect(publishedCount([{ status: "published" }, { status: "draft" }, { status: "published" }])).toBe(2);
  });

  it("maps status to a badge tone", () => {
    expect(seriesTone("published")).toBe("mint");
    expect(seriesTone("draft")).toBe("neutral");
    expect(seriesTone("archived")).toBe("outline");
  });
});
