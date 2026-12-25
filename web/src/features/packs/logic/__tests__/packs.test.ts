import { describe, expect, it } from "vitest";
import { nextPackStatus, packName, packTone, toggleId } from "../packs";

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
