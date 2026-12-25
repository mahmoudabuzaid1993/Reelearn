import type { DecisionAxis, DecisionTrait, EngagementLevel, LearnerProfile, ProfileOverview, ProfilePreference } from "@/lib/api/types";

export type Tone = "mint" | "ink" | "neutral" | "coral" | "outline";

/** Colour for how regularly someone learns. Coral marks attention needed, never a fault. */
export function levelTone(level: EngagementLevel): Tone {
  switch (level) {
    case "champion":
    case "steady":
      return "mint";
    case "slipping":
      return "coral";
    case "occasional":
      return "ink";
    default:
      return "neutral";
  }
}

export function riskTone(risk: "low" | "medium" | "high"): Tone {
  return risk === "high" ? "coral" : risk === "medium" ? "ink" : "neutral";
}

/** `08:00` for an hour of the day. */
export function hourLabel(hour: number): string {
  return `${String(hour).padStart(2, "0")}:00`;
}

/** The buckets worth showing: those the person started at least once, busiest first. */
export function shownBuckets(pref: ProfilePreference): ProfilePreference["buckets"] {
  return [...pref.buckets].filter((b) => b.starts > 0).sort((a, b) => b.starts - a.starts);
}

/** Index of the busiest weekday (0 = Monday), or null when there is no activity. */
export function busiestWeekday(weekdays: number[]): number | null {
  let best: number | null = null;
  weekdays.forEach((share, i) => {
    if (share > 0 && (best === null || share > (weekdays[best] ?? 0))) best = i;
  });
  return best;
}

export type PeopleFilter = "all" | EngagementLevel | "at_risk";

export function filterPeople(people: ProfileOverview["people"], filter: PeopleFilter, search: string): ProfileOverview["people"] {
  const q = search.trim().toLowerCase();
  return people.filter((p) => {
    if (filter === "at_risk" && p.drop_off_risk !== "high") return false;
    if (filter !== "all" && filter !== "at_risk" && p.level !== filter) return false;
    if (!q) return true;
    return [p.full_name, p.job_title ?? "", p.location ?? "", p.top_interest ?? ""].some((v) => v.toLowerCase().includes(q));
  });
}

/** Whether there is anything to say about the person yet. */
export function hasEvidence(profile: LearnerProfile): boolean {
  return profile.personalized && profile.evidence.confidence !== "none";
}

/** Where the marker sits on a two-pole bar, kept inside the track. */
export function axisPosition(position: number): number {
  if (!Number.isFinite(position)) return 50;
  return Math.max(0, Math.min(100, Math.round(position)));
}

/** The pole someone leans to on an axis, or null when they are balanced. */
export function leanTrait(axis: Pick<DecisionAxis, "lean" | "low" | "high">): DecisionTrait | null {
  return axis.lean === "low" ? axis.low : axis.lean === "high" ? axis.high : null;
}

export type DecisionStyleState = "hidden" | "off" | "not_enough" | "shown";

/** What the "How they tend to decide" section shows for a profile. */
export function decisionStyleState(profile: Pick<LearnerProfile, "personalized" | "decision_style" | "decision_style_visible_to_company">): DecisionStyleState {
  if (!profile.personalized) return "hidden";
  if (!profile.decision_style_visible_to_company) return "off";
  return profile.decision_style ? "shown" : "not_enough";
}
