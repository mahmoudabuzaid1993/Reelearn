import type { Assignment, AuditEntry, EngineSettings, Export, GenerationJob, Group, Integration, Moment, Reel, Source, Tenant, Topic, User, PackOrder } from "@/lib/api/types";
import { freshAi, type MockAi } from "./fixtures/ai";
import { enginePresets } from "./fixtures/engine";
import { assignments, jobs, moments, reels, sources, topics } from "./fixtures/content";
import { packs, seriesList, type MockPack, type MockSeries } from "./fixtures/catalog";
import { audit, exportsList, groups, integrations, tenant, users } from "./fixtures/tenant";

export interface JobRun {
  startedAt: number;
  stepMs: number;
  /** When a retry happened, steps before this index are already done. */
  resumeFrom: number;
}

export interface MockDb {
  tenant: Tenant;
  users: User[];
  groups: Group[];
  topics: Topic[];
  assignments: Assignment[];
  sources: Source[];
  moments: Moment[];
  jobs: GenerationJob[];
  jobRuns: Record<string, JobRun>;
  reels: Reel[];
  exports: Export[];
  integrations: Integration[];
  audit: AuditEntry[];
  engine: EngineSettings;
  ai: MockAi;
  /** Individual learning profiles: off until an admin switches them on. */
  profiles?: { enabled: boolean; enabledAt: string | null; decisionStyles?: boolean };
  series: MockSeries[];
  packs: MockPack[];
  /** When this company installed each pack, by pack id. */
  packInstalls: Record<string, string>;
  /** This company's and other companies' pack orders, newest first. */
  packOrders: PackOrder[];
  challenges: Record<string, string>;
  onboarding: { topicsDone: boolean; deliveryDone: boolean };
}

const STORAGE_KEY = "reelearn.mockdb.v1";

function clone<T>(value: T): T {
  return JSON.parse(JSON.stringify(value)) as T;
}

export function freshDb(): MockDb {
  return clone({
    tenant,
    users,
    groups,
    topics,
    assignments,
    sources,
    moments,
    jobs,
    jobRuns: {},
    reels,
    exports: exportsList,
    integrations,
    audit,
    engine: enginePresets.balanced!,
    ai: freshAi(),
    series: seriesList,
    packs,
    packInstalls: {},
    packOrders: [],
    challenges: {},
    onboarding: { topicsDone: true, deliveryDone: true },
  });
}

function load(): MockDb {
  if (typeof window === "undefined") return freshDb();
  try {
    const raw = window.localStorage.getItem(STORAGE_KEY);
    if (raw) {
      const stored = JSON.parse(raw) as MockDb;
      // Copies saved before the AI layer existed.
      stored.ai ??= freshAi();
      // Copies saved before series and topic packs existed.
      const fresh = freshDb();
      stored.series ??= fresh.series;
      stored.packs ??= fresh.packs;
      stored.packInstalls ??= {};
      // Copies saved before packs had prices and orders.
      stored.packOrders ??= [];
      for (const pack of stored.packs) {
        pack.price_halalas ??= 0;
        pack.currency ??= "SAR";
      }
      for (const pack of fresh.packs) if (!stored.packs.some((p) => p.id === pack.id)) stored.packs.push(pack);
      for (const i of stored.integrations) if (i.kind !== "hris_bayzat") i.available = true;
      return stored;
    }
  } catch {
    // fall through to a fresh copy
  }
  return freshDb();
}

export let db: MockDb = load();

export function persist(): void {
  if (typeof window === "undefined") return;
  try {
    window.localStorage.setItem(STORAGE_KEY, JSON.stringify(db));
  } catch {
    // storage may be unavailable (private mode); the in-memory copy still works
  }
}

export function resetDb(): MockDb {
  db = freshDb();
  persist();
  return db;
}

let counter = 0;
export function newId(): string {
  counter += 1;
  const rand = Math.floor(Math.random() * 0xffffffff).toString(16).padStart(8, "0");
  return `00000000-0000-4000-9000-${String(counter).padStart(4, "0")}${rand}`;
}

export function nowIso(): string {
  return new Date().toISOString();
}

export function record(entry: Omit<AuditEntry, "id" | "at">): void {
  db.audit.unshift({ id: newId(), at: nowIso(), ...entry });
}
