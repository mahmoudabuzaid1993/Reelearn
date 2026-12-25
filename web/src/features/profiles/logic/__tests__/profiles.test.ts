import { describe, expect, it } from "vitest";
import type { LearnerProfile, ProfileOverview } from "@/lib/api/types";
import { axisPosition, busiestWeekday, decisionStyleState, filterPeople, hasEvidence, hourLabel, leanTrait, levelTone, riskTone, shownBuckets } from "../profiles";

const person = (over: Partial<ProfileOverview["people"][number]>): ProfileOverview["people"][number] => ({
  user_id: "u1",
  full_name: "Sara Al-Qahtani",
  job_title: "Cashier",
  location: "Store 12",
  level: "steady",
  drop_off_risk: "low",
  active_days_28: 9,
  last_active_on: "2026-12-10",
  top_interest: "Customer service",
  confidence: "medium",
  personalized: true,
  ...over,
});

describe("learner profiles", () => {
  it("colours levels and risk without marking anyone as failing", () => {
    expect(levelTone("champion")).toBe("mint");
    expect(levelTone("slipping")).toBe("coral");
    expect(levelTone("inactive")).toBe("neutral");
    expect(riskTone("high")).toBe("coral");
    expect(riskTone("low")).toBe("neutral");
  });

  it("formats hours and finds the busiest weekday", () => {
    expect(hourLabel(8)).toBe("08:00");
    expect(busiestWeekday([0.1, 0.4, 0.2, 0, 0, 0, 0.3])).toBe(1);
    expect(busiestWeekday([0, 0, 0, 0, 0, 0, 0])).toBeNull();
  });

  it("shows only started buckets, busiest first", () => {
    const out = shownBuckets({
      preferred: "under_20s",
      buckets: [
        { key: "20_35s", starts: 4, share: 0.2, completion_rate: 0.5, lift: 0.8 },
        { key: "under_20s", starts: 12, share: 0.6, completion_rate: 0.9, lift: 1.3 },
        { key: "over_70s", starts: 0, share: 0, completion_rate: 0, lift: 1 },
      ],
    });
    expect(out.map((b) => b.key)).toEqual(["under_20s", "20_35s"]);
  });

  it("filters people by level, risk and search", () => {
    const people = [person({}), person({ user_id: "u2", full_name: "Rizwan Ahmed", level: "slipping", drop_off_risk: "high", top_interest: "Store safety" })];
    expect(filterPeople(people, "all", "")).toHaveLength(2);
    expect(filterPeople(people, "slipping", "").map((p) => p.user_id)).toEqual(["u2"]);
    expect(filterPeople(people, "at_risk", "").map((p) => p.user_id)).toEqual(["u2"]);
    expect(filterPeople(people, "all", "safety").map((p) => p.user_id)).toEqual(["u2"]);
    expect(filterPeople(people, "all", "cashier")).toHaveLength(2);
  });

  it("needs personalisation and signals before saying anything", () => {
    const base = { personalized: true, evidence: { signals: 40, confidence: "medium", window_days: 90 } } as LearnerProfile;
    expect(hasEvidence(base)).toBe(true);
    expect(hasEvidence({ ...base, personalized: false })).toBe(false);
    expect(hasEvidence({ ...base, evidence: { signals: 2, confidence: "none", window_days: 90 } })).toBe(false);
  });
});

describe("decision style", () => {
  const axis = { low: "cautious", high: "bold" } as const;

  it("keeps the marker on the bar", () => {
    expect(axisPosition(31.4)).toBe(31);
    expect(axisPosition(-5)).toBe(0);
    expect(axisPosition(140)).toBe(100);
    expect(axisPosition(Number.NaN)).toBe(50);
  });

  it("names the pole someone leans to, or none when balanced", () => {
    expect(leanTrait({ ...axis, lean: "low" })).toBe("cautious");
    expect(leanTrait({ ...axis, lean: "high" })).toBe("bold");
    expect(leanTrait({ ...axis, lean: "balanced" })).toBeNull();
  });

  it("decides what the section shows", () => {
    const style = { decisions: 14, style: null, axes: [] };
    expect(decisionStyleState({ personalized: false, decision_style: null, decision_style_visible_to_company: true })).toBe("hidden");
    expect(decisionStyleState({ personalized: true, decision_style: null, decision_style_visible_to_company: false })).toBe("off");
    expect(decisionStyleState({ personalized: true, decision_style: null, decision_style_visible_to_company: true })).toBe("not_enough");
    expect(decisionStyleState({ personalized: true, decision_style: style, decision_style_visible_to_company: true })).toBe("shown");
  });
});
