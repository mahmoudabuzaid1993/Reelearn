import type { DecisionStyle, LearnerProfile, ProfileOverview } from "@/lib/api/types";
import { IDS } from "./ids";

type PersonRow = ProfileOverview["people"][number];

const people: PersonRow[] = [
  { user_id: IDS.users.sara, full_name: "Sara Al-Qahtani", job_title: "Cashier", location: "Store 12 · Jeddah", level: "champion", drop_off_risk: "low", active_days_28: 17, last_active_on: "2026-12-10", top_interest: "Customer service", confidence: "high", personalized: true },
  { user_id: IDS.users.rizwan, full_name: "Rizwan Ahmed", job_title: "Warehouse associate", location: "Jeddah warehouse", level: "slipping", drop_off_risk: "high", active_days_28: 3, last_active_on: "2026-11-27", top_interest: "Store safety", confidence: "medium", personalized: true },
  { user_id: IDS.users.mohammad, full_name: "Mohammad A.", job_title: "Stock clerk", location: "Store 12 · Jeddah", level: "steady", drop_off_risk: "low", active_days_28: 8, last_active_on: "2026-12-09", top_interest: "Store safety", confidence: "medium", personalized: true },
  { user_id: IDS.users.fatimah, full_name: "Fatimah Noor", job_title: "Cashier", location: "Store 12 · Jeddah", level: "occasional", drop_off_risk: "medium", active_days_28: 2, last_active_on: "2026-12-04", top_interest: null, confidence: "none", personalized: false },
];

/** The company-wide view; `people` only when individual profiles are on. */
export function profileOverview(enabled: boolean, enabledAt: string | null, decisionStyles = false): ProfileOverview {
  return {
    enabled,
    enabled_at: enabledAt,
    decision_styles: enabled && decisionStyles,
    learners: 7,
    levels: [
      { level: "champion", people: 3 },
      { level: "steady", people: null },
      { level: "occasional", people: null },
      { level: "slipping", people: null },
      { level: "inactive", people: 0 },
      { level: "new", people: 0 },
    ],
    people: enabled ? people : [],
  };
}

const share = (hot: Record<number, number>, size: number) => Array.from({ length: size }, (_, i) => hot[i] ?? 0);

/** How Sara tends to choose in decision reels. The others have not made enough decisions yet. */
const saraStyle: DecisionStyle = {
  decisions: 14,
  style: "diplomatic",
  axes: [
    { axis: "rules", low: "by_the_book", high: "flexible", position: 31, lean: "low", choices: 9 },
    { axis: "risk", low: "cautious", high: "bold", position: 48, lean: "balanced", choices: 6 },
    { axis: "pace", low: "thorough", high: "fast", position: 64, lean: "high", choices: 7 },
    { axis: "autonomy", low: "consults", high: "independent", position: 52, lean: "balanced", choices: 5 },
    { axis: "voice", low: "diplomatic", high: "direct", position: 18, lean: "low", choices: 11 },
    { axis: "focus", low: "company_first", high: "customer_first", position: 71, lean: "high", choices: 8 },
  ],
};

export function learnerProfile(userId: string, decisionStyles = false): LearnerProfile | null {
  const row = people.find((p) => p.user_id === userId);
  if (!row) return null;
  const person = { id: row.user_id, full_name: row.full_name, job_title: row.job_title ?? null, location: row.location ?? null };
  const engagement = { level: row.level, drop_off_risk: row.drop_off_risk, active_days_28: row.active_days_28, sessions_28: row.active_days_28 + 2, minutes_28: row.active_days_28 * 4.5, streak_current: row.level === "champion" ? 9 : 0, last_active_on: row.last_active_on ?? null };
  const empty = { preferred: null, buckets: [] };
  if (!row.personalized) {
    return { person, visible_to_company: true, decision_style: null, decision_style_visible_to_company: decisionStyles, personalized: false, evidence: { signals: 0, confidence: "none", window_days: 90 }, engagement, interests: [], tags: [], length: empty, style: empty, rhythm: { daypart: null, best_hour: null, weekdays: share({}, 7), hours: share({}, 24) }, traits: [], mastery: [], suggestions: [] };
  }
  return {
    person,
    visible_to_company: true,
    personalized: true,
    evidence: { signals: 212, confidence: "high", window_days: 90 },
    engagement,
    interests: [
      { topic_id: IDS.topics.customerService, name: "Customer service", interest: 88, chosen: "follow" },
      { topic_id: IDS.topics.storeSafety, name: "Store safety", interest: 54, chosen: null },
      { topic_id: IDS.topics.aml, name: "AML", interest: 21, chosen: null },
    ],
    tags: [{ tag: "greeting", interest: 80 }, { tag: "returns", interest: 62 }, { tag: "ramadan", interest: 40 }],
    length: {
      preferred: "under_20s",
      buckets: [
        { key: "under_20s", starts: 64, share: 0.52, completion_rate: 0.92, lift: 1.21 },
        { key: "20_35s", starts: 41, share: 0.33, completion_rate: 0.71, lift: 0.93 },
        { key: "50_70s", starts: 18, share: 0.15, completion_rate: 0.44, lift: 0.58 },
      ],
    },
    style: {
      preferred: null,
      buckets: [
        { key: "ai_avatar", starts: 90, share: 0.73, completion_rate: 0.78, lift: 1.02 },
        { key: "motion", starts: 33, share: 0.27, completion_rate: 0.73, lift: 0.96 },
      ],
    },
    rhythm: { daypart: "morning", best_hour: 8, weekdays: share({ 0: 0.3, 1: 0.2, 2: 0.2, 3: 0.2, 6: 0.1 }, 7), hours: share({ 8: 0.5, 9: 0.3, 13: 0.2 }, 24) },
    traits: ["finisher", "collector"],
    mastery: [
      { topic_id: IDS.topics.customerService, name: "Customer service", level: "strong", next_review_on: "2026-12-14" },
      { topic_id: IDS.topics.storeSafety, name: "Store safety", level: "building", next_review_on: "2026-12-12" },
    ],
    suggestions: [{ reel_id: IDS.reels.customerName, title: "Use the customer's name once", topic: "Customer service", reason: "followed" }],
    decision_style: decisionStyles && userId === IDS.users.sara ? saraStyle : null,
    decision_style_visible_to_company: decisionStyles,
  };
}
