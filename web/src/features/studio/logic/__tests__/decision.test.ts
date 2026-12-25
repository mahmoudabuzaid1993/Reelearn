import { describe, expect, it } from "vitest";
import { canAddTrait, gradeFor, gradeTone, missingConsequences, optionsPayload, outcomeNeedsRender, toggleTrait, TRAIT_AXES, TRAITS } from "../decision";
import { reelEditSchema } from "../../studio.schema";

describe("decision traits", () => {
  it("has twelve traits in six pairs", () => {
    expect(TRAIT_AXES).toHaveLength(6);
    expect(new Set(TRAITS).size).toBe(12);
  });

  it("adds and removes a trait, and ignores a third", () => {
    expect(toggleTrait([], "cautious")).toEqual(["cautious"]);
    expect(toggleTrait(["cautious"], "cautious")).toEqual([]);
    expect(toggleTrait(["cautious", "fast"], "direct")).toEqual(["cautious", "fast"]);
    expect(toggleTrait(["cautious", "fast"], "fast")).toEqual(["cautious"]);
  });

  it("only lets a chip switch on while there is room", () => {
    expect(canAddTrait(["cautious"], "fast")).toBe(true);
    expect(canAddTrait(["cautious", "fast"], "direct")).toBe(false);
    expect(canAddTrait(["cautious", "fast"], "fast")).toBe(true);
  });
});

describe("decision grades", () => {
  it("grades the correct option best and the others acceptable or poor", () => {
    expect(gradeFor("B", "B", "poor")).toBe("best");
    expect(gradeFor("A", "B", "acceptable")).toBe("acceptable");
    expect(gradeFor("A", "B", undefined)).toBe("poor");
    // Only one option is the best one: a stale "best" on another option falls back to poor.
    expect(gradeFor("A", "B", "best")).toBe("poor");
  });

  it("never uses the coral tone for a poor choice", () => {
    expect(gradeTone("poor")).toBe("neutral");
    expect(gradeTone("acceptable")).toBe("ink");
    expect(gradeTone("best")).toBe("mint");
  });
});

describe("options payload", () => {
  const options = [
    { key: "A", text: "Refuse", consequence: " They leave. ", grade: "best" as const, traits: ["direct" as const, "direct" as const, "fast" as const, "bold" as const] },
    { key: "B", text: "Offer credit", consequence: "They accept.", grade: "poor" as const, traits: [] },
    { key: "C", text: "Cash back", consequence: "", grade: "acceptable" as const },
  ];

  it("sends text only for a lesson", () => {
    expect(optionsPayload(options, "B", false)).toEqual([
      { key: "A", text: "Refuse" },
      { key: "B", text: "Offer credit" },
      { key: "C", text: "Cash back" },
    ]);
  });

  it("sends trimmed consequences, settled grades and at most two distinct traits for a decision", () => {
    expect(optionsPayload(options, "B", true)).toEqual([
      { key: "A", text: "Refuse", consequence: "They leave.", grade: "poor", traits: ["direct", "fast"] },
      { key: "B", text: "Offer credit", consequence: "They accept.", grade: "best", traits: [] },
      { key: "C", text: "Cash back", consequence: "", grade: "acceptable", traits: [] },
    ]);
  });

  it("lists the options that still need a consequence", () => {
    expect(missingConsequences(options)).toEqual(["C"]);
    expect(missingConsequences([{ key: "A", text: "x", consequence: "  " }])).toEqual(["A"]);
  });
});

describe("outcome clip", () => {
  it("needs a render when the script changed or was never rendered", () => {
    expect(outcomeNeedsRender("Done well.", "Done well.", "https://x/clip.mp4")).toBe(false);
    expect(outcomeNeedsRender("Done well.", "Done better.", "https://x/clip.mp4")).toBe(true);
    expect(outcomeNeedsRender("Done well.", "Done well.", null)).toBe(true);
    expect(outcomeNeedsRender(null, "", null)).toBe(false);
  });
});

describe("reel edit schema", () => {
  const base = {
    title: "No receipt",
    script: "A customer has no receipt and the queue is growing.",
    format: "lesson" as const,
    question: {
      prompt: "What do you do?",
      options: [
        { key: "A", text: "Refuse" },
        { key: "B", text: "Offer credit" },
        { key: "C", text: "Cash back" },
      ],
      correct_key: "B",
    },
  };

  it("accepts a lesson without consequences", () => {
    expect(reelEditSchema.safeParse(base).success).toBe(true);
  });

  it("needs a consequence on every option of a decision", () => {
    const result = reelEditSchema.safeParse({ ...base, format: "decision" });
    expect(result.success).toBe(false);
    expect(result.error?.issues.map((i) => i.path.join("."))).toEqual(["question.options.0.consequence", "question.options.1.consequence", "question.options.2.consequence"]);
    const filled = { ...base, format: "decision" as const, question: { ...base.question, options: base.question.options.map((o) => ({ ...o, consequence: "Something happens." })) } };
    expect(reelEditSchema.safeParse(filled).success).toBe(true);
  });

  it("refuses a third trait", () => {
    const three = { ...base, question: { ...base.question, options: base.question.options.map((o) => ({ ...o, traits: ["bold", "fast", "direct"] })) } };
    expect(reelEditSchema.safeParse(three).success).toBe(false);
  });
});
