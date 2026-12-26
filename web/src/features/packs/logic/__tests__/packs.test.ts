import { describe, expect, it } from "vitest";
import { formatMoney, nextPackStatus, orderTone, packName, packState, packTone, parsePrice, priceInput, toggleId } from "../packs";

describe("packs", () => {
  it("shows the Arabic name in the Arabic console when there is one", () => {
    const pack = { name: "Retail essentials", name_ar: "أساسيات البيع بالتجزئة" };
    expect(packName(pack, "ar")).toBe("أساسيات البيع بالتجزئة");
    expect(packName(pack, "en")).toBe("Retail essentials");
    expect(packName({ name: "Retail essentials", name_ar: null }, "ar")).toBe("Retail essentials");
  });

  it("publishes drafts and retired packs, and retires published ones", () => {
    expect(nextPackStatus("draft")).toBe("published");
    expect(nextPackStatus("retired")).toBe("published");
    expect(nextPackStatus("published")).toBe("retired");
  });

  it("maps status to a badge tone", () => {
    expect(packTone("published")).toBe("mint");
    expect(packTone("draft")).toBe("neutral");
    expect(packTone("retired")).toBe("outline");
  });

  it("adds an id once and removes it", () => {
    expect(toggleId(["a"], "b", true)).toEqual(["a", "b"]);
    expect(toggleId(["a", "b"], "b", true)).toEqual(["a", "b"]);
    expect(toggleId(["a", "b"], "a", false)).toEqual(["b"]);
  });
});

describe("pack prices", () => {
  it("shows halalas as riyals with two decimals", () => {
    expect(formatMoney(115_000, "SAR", "en").replace(/\s/g, " ")).toBe("SAR 1,150.00");
    expect(formatMoney(1_250, "SAR", "en").replace(/\s/g, " ")).toBe("SAR 12.50");
    expect(formatMoney(0, "SAR", "en").replace(/\s/g, " ")).toBe("SAR 0.00");
  });

  it("keeps Western digits and two decimals in Arabic", () => {
    const text = formatMoney(115_000, "SAR", "ar");
    expect(text).toMatch(/1,150\.00/);
    expect(text).not.toMatch(/[٠-٩]/);
  });

  it("reads a typed price: empty or 0 is free, otherwise at least one riyal", () => {
    expect(parsePrice("")).toBe(0);
    expect(parsePrice("0")).toBe(0);
    expect(parsePrice("1000")).toBe(100_000);
    expect(parsePrice(" 12.5 ")).toBe(1_250);
    expect(parsePrice("12,50")).toBe(1_250);
    expect(parsePrice("1")).toBe(100);
    expect(parsePrice("0.5")).toBeNull();
    expect(parsePrice("12.345")).toBeNull();
    expect(parsePrice("-3")).toBeNull();
    expect(parsePrice("free")).toBeNull();
  });

  it("fills the price field from halalas", () => {
    expect(priceInput(0)).toBe("");
    expect(priceInput(100_000)).toBe("1000");
    expect(priceInput(1_250)).toBe("12.5");
    expect(parsePrice(priceInput(1_250))).toBe(1_250);
  });
});

describe("pack orders", () => {
  const base = { installed_at: null, entitled: false, order: null };

  it("offers Install for a free or paid-for pack and Buy for a priced one", () => {
    expect(packState({ ...base, entitled: true })).toBe("install");
    expect(packState(base)).toBe("buy");
    expect(packState({ ...base, installed_at: "2026-12-01T08:00:00Z", entitled: true })).toBe("installed");
  });

  it("shows an open order until it is paid, cancelled or expired", () => {
    expect(packState({ ...base, order: { status: "pending" } })).toBe("ordered");
    expect(packState({ ...base, order: { status: "cancelled" } })).toBe("buy");
    expect(packState({ ...base, order: { status: "expired" } })).toBe("buy");
    // A paid order makes the pack entitled; the pack then installs like a free one.
    expect(packState({ ...base, entitled: true, order: { status: "paid" } })).toBe("install");
  });

  it("tones an order by its status, never in red", () => {
    expect(orderTone("paid")).toBe("mint");
    expect(orderTone("pending")).toBe("neutral");
    expect(orderTone("cancelled")).toBe("outline");
    expect(orderTone("expired")).toBe("outline");
  });
});
