import type { DecisionGrade, DecisionTrait } from "@/lib/api/types";

/** The six decision-style axes, each a pair of poles. A trait says how an option decides, never whether it is right. */
export const TRAIT_AXES: readonly (readonly [DecisionTrait, DecisionTrait])[] = [
  ["by_the_book", "flexible"],
  ["cautious", "bold"],
  ["thorough", "fast"],
  ["consults", "independent"],
  ["diplomatic", "direct"],
  ["company_first", "customer_first"],
];

export const TRAITS: readonly DecisionTrait[] = TRAIT_AXES.flat();
export const MAX_TRAITS = 2;
/** Grades an author can give an option that is not the best one. */
export const OTHER_GRADES: readonly Exclude<DecisionGrade, "best">[] = ["acceptable", "poor"];

/** Add or remove a trait; an option carries at most two, so a third is ignored. */
export function toggleTrait(current: readonly DecisionTrait[], trait: DecisionTrait): DecisionTrait[] {
  if (current.includes(trait)) return current.filter((t) => t !== trait);
  if (current.length >= MAX_TRAITS) return [...current];
  return [...current, trait];
}

/** Whether a chip can still be switched on. */
export function canAddTrait(current: readonly DecisionTrait[], trait: DecisionTrait): boolean {
  return current.includes(trait) || current.length < MAX_TRAITS;
}

/** The grade the server will store: the best option is the correct one, the others are acceptable or poor. */
export function gradeFor(key: string, correctKey: string, grade: DecisionGrade | undefined): DecisionGrade {
  if (key === correctKey) return "best";
  return grade === "acceptable" ? "acceptable" : "poor";
}

export interface OptionDraft {
  key: string;
  text: string;
  consequence?: string;
  grade?: DecisionGrade;
  traits?: DecisionTrait[];
}

/** What to send for the options: a lesson carries text only, a decision carries consequence, grade and traits. */
export function optionsPayload(options: readonly OptionDraft[], correctKey: string, decision: boolean): OptionDraft[] {
  if (!decision) return options.map((o) => ({ key: o.key, text: o.text }));
  return options.map((o) => ({
    key: o.key,
    text: o.text,
    consequence: (o.consequence ?? "").trim(),
    grade: gradeFor(o.key, correctKey, o.grade),
    traits: [...new Set(o.traits ?? [])].slice(0, MAX_TRAITS),
  }));
}

/** Keys of the options that still need a consequence. */
export function missingConsequences(options: readonly OptionDraft[]): string[] {
  return options.filter((o) => !(o.consequence ?? "").trim()).map((o) => o.key);
}

/** Neutral tones only: a poor choice is never shown in red. */
export function gradeTone(grade: DecisionGrade): "mint" | "ink" | "neutral" {
  return grade === "best" ? "mint" : grade === "acceptable" ? "ink" : "neutral";
}

/** The rendered outcome clip is stale once the outcome script differs from the saved one. */
export function outcomeNeedsRender(saved: string | null | undefined, draft: string | null | undefined, videoUrl: string | null | undefined): boolean {
  const next = (draft ?? "").trim();
  if (!next) return false;
  return next !== (saved ?? "").trim() || !videoUrl;
}
