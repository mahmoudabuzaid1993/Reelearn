"use client";

import { useLocale, useTranslations } from "next-intl";
import { useMemo, useState } from "react";
import { useProfile, useProfiles, useSetProfiles } from "@/lib/api/hooks/ai";
import type { DecisionStyle, LearnerProfile, ProfileOverview, ProfilePreference } from "@/lib/api/types";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardBody, CardHeader } from "@/components/ui/card";
import { Dialog } from "@/components/ui/dialog";
import { EmptyState } from "@/components/ui/empty-state";
import { ErrorNotice } from "@/components/ui/error-notice";
import { Field } from "@/components/ui/field";
import { Input, Select, Switch } from "@/components/ui/input";
import { PageHeader } from "@/components/ui/page-header";
import { SkeletonRows } from "@/components/ui/skeleton";
import { Table, Td, Th, Tr } from "@/components/ui/table";
import { useToast } from "@/components/ui/toast";
import { axisPosition, busiestWeekday, decisionStyleState, filterPeople, hasEvidence, hourLabel, leanTrait, levelTone, riskTone, shownBuckets, type PeopleFilter } from "./logic/profiles";

const LEVELS = ["champion", "steady", "occasional", "slipping", "inactive", "new"] as const;

/** How each person likes to learn, for planning content. Admins only, and only once the company switches it on. */
export function ProfilesView() {
  const t = useTranslations("profiles");
  const query = useProfiles();
  const [confirming, setConfirming] = useState(false);
  const [confirmingStyles, setConfirmingStyles] = useState(false);
  const [open, setOpen] = useState<string | null>(null);

  if (query.isPending) return <SkeletonRows rows={8} />;
  if (query.isError) return <ErrorNotice error={query.error} onRetry={() => void query.refetch()} />;
  const data = query.data;
  return (
    <>
      <PageHeader title={t("title")} description={t("subtitle")} />
      <div className="flex flex-col gap-6">
        <SwitchCard data={data} onEnable={() => setConfirming(true)} />
        <DecisionStylesCard data={data} onEnable={() => setConfirmingStyles(true)} />
        <LevelsCard data={data} />
        {data.enabled ? <PeopleCard people={data.people} onOpen={setOpen} /> : null}
      </div>
      <EnableDialog open={confirming} onClose={() => setConfirming(false)} />
      <DecisionStylesDialog open={confirmingStyles} onClose={() => setConfirmingStyles(false)} />
      <ProfileDialog userId={open} onClose={() => setOpen(null)} />
    </>
  );
}

function SwitchCard({ data, onEnable }: { data: ProfileOverview; onEnable: () => void }) {
  const t = useTranslations("profiles.switch");
  const locale = useLocale();
  const set = useSetProfiles();
  const { toast } = useToast();
  const since = data.enabled_at ? new Intl.DateTimeFormat(locale === "ar" ? "ar-SA-u-ca-gregory" : "en-GB", { dateStyle: "medium" }).format(new Date(data.enabled_at)) : null;
  return (
    <Card data-testid="profiles-switch">
      <CardHeader
        title={
          <span className="flex flex-wrap items-center gap-2">
            {t("title")}
            <Badge tone={data.enabled ? "mint" : "neutral"}>{data.enabled ? t("on") : t("off")}</Badge>
          </span>
        }
        description={data.enabled && since ? t("onSince", { date: since }) : t("offHint")}
        actions={
          data.enabled ? (
            <Button
              loading={set.isPending}
              onClick={() => set.mutate({ enabled: false }, { onSuccess: () => toast({ title: t("turnedOff"), tone: "success" }) })}
            >
              {t("turnOff")}
            </Button>
          ) : (
            <Button variant="primary" onClick={onEnable}>
              {t("turnOn")}
            </Button>
          )
        }
      />
      <CardBody>
        <ul className="list-disc space-y-1 ps-5 text-sm text-slate">
          <li>{t("rules.purpose")}</li>
          <li>{t("rules.same")}</li>
          <li>{t("rules.noAnswers")}</li>
          <li>{t("rules.optOut")}</li>
          <li>{t("rules.audit")}</li>
        </ul>
        {set.error ? <ErrorNotice error={set.error} /> : null}
      </CardBody>
    </Card>
  );
}

function EnableDialog({ open, onClose }: { open: boolean; onClose: () => void }) {
  const t = useTranslations("profiles.enable");
  const tc = useTranslations("settings");
  const set = useSetProfiles();
  const { toast } = useToast();
  const [informed, setInformed] = useState(false);
  const [purpose, setPurpose] = useState(false);
  const close = () => {
    setInformed(false);
    setPurpose(false);
    onClose();
  };
  return (
    <Dialog
      open={open}
      onClose={close}
      title={t("title")}
      description={t("description")}
      footer={
        <>
          <Button onClick={close}>{tc("cancel")}</Button>
          <Button
            variant="primary"
            disabled={!informed || !purpose}
            loading={set.isPending}
            onClick={() =>
              set.mutate(
                { enabled: true, employees_informed: informed },
                {
                  onSuccess: () => {
                    toast({ title: t("done"), tone: "success" });
                    close();
                  },
                },
              )
            }
          >
            {t("confirm")}
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-3 text-sm text-ink">
        <label className="flex items-start gap-2">
          <input type="checkbox" className="mt-1" checked={informed} onChange={(e) => setInformed(e.target.checked)} />
          <span>{t("informed")}</span>
        </label>
        <label className="flex items-start gap-2">
          <input type="checkbox" className="mt-1" checked={purpose} onChange={(e) => setPurpose(e.target.checked)} />
          <span>{t("purpose")}</span>
        </label>
        <p className="rounded-[10px] bg-paper px-3 py-2 text-xs text-slate">{t("legal")}</p>
        {set.error ? <ErrorNotice error={set.error} /> : null}
      </div>
    </Dialog>
  );
}

/** The second switch: whether a profile also shows how the person tends to decide. Only while profiles are on. */
function DecisionStylesCard({ data, onEnable }: { data: ProfileOverview; onEnable: () => void }) {
  const t = useTranslations("profiles.decisionStyles");
  const ts = useTranslations("profiles.switch");
  const set = useSetProfiles();
  const { toast } = useToast();
  const on = data.enabled && data.decision_styles === true;
  return (
    <Card data-testid="decision-styles-switch">
      <CardBody className="flex flex-col gap-3">
        <Switch
          checked={on}
          disabled={!data.enabled || set.isPending}
          ariaLabel={t("title")}
          label={
            <span className="flex flex-wrap items-center gap-2 font-display text-[15px] font-semibold">
              {t("title")}
              <Badge tone={on ? "mint" : "neutral"}>{on ? ts("on") : ts("off")}</Badge>
            </span>
          }
          description={!data.enabled ? t("needsProfiles") : on ? t("onHint") : t("offHint")}
          onChange={(next) => {
            if (next) onEnable();
            else set.mutate({ enabled: true, decision_styles: false }, { onSuccess: () => toast({ title: t("turnedOff"), tone: "success" }) });
          }}
        />
        <p className="rounded-[10px] bg-paper px-3 py-2 text-xs text-slate">{t("notice")}</p>
        {set.error ? <ErrorNotice error={set.error} /> : null}
      </CardBody>
    </Card>
  );
}

function DecisionStylesDialog({ open, onClose }: { open: boolean; onClose: () => void }) {
  const t = useTranslations("profiles.decisionStyles");
  const tc = useTranslations("settings");
  const set = useSetProfiles();
  const { toast } = useToast();
  const [informed, setInformed] = useState(false);
  const [purpose, setPurpose] = useState(false);
  const close = () => {
    setInformed(false);
    setPurpose(false);
    set.reset();
    onClose();
  };
  return (
    <Dialog
      open={open}
      onClose={close}
      title={t("enable.title")}
      description={t("enable.description")}
      footer={
        <>
          <Button onClick={close}>{tc("cancel")}</Button>
          <Button
            variant="primary"
            disabled={!informed || !purpose}
            loading={set.isPending}
            onClick={() =>
              set.mutate(
                { enabled: true, decision_styles: true, employees_informed: informed },
                {
                  onSuccess: () => {
                    toast({ title: t("enable.done"), tone: "success" });
                    close();
                  },
                },
              )
            }
          >
            {t("enable.confirm")}
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-3 text-sm text-ink">
        <label className="flex items-start gap-2">
          <input type="checkbox" className="mt-1" checked={informed} onChange={(e) => setInformed(e.target.checked)} />
          <span>{t("enable.informed")}</span>
        </label>
        <label className="flex items-start gap-2">
          <input type="checkbox" className="mt-1" checked={purpose} onChange={(e) => setPurpose(e.target.checked)} />
          <span>{t("enable.purpose")}</span>
        </label>
        {set.error ? <ErrorNotice error={set.error} /> : null}
      </div>
    </Dialog>
  );
}

function LevelsCard({ data }: { data: ProfileOverview }) {
  const t = useTranslations("profiles");
  return (
    <Card>
      <CardHeader title={t("levels.title")} description={t("levels.hint", { n: data.learners })} />
      <CardBody className="grid grid-cols-2 gap-3 sm:grid-cols-3 lg:grid-cols-6">
        {LEVELS.map((level) => {
          const row = data.levels.find((l) => l.level === level);
          const people = row?.people;
          return (
            <div key={level} className="rounded-[10px] border border-line px-3 py-3" data-testid={`level-${level}`}>
              <Badge tone={levelTone(level)}>{t(`level.${level}.label`)}</Badge>
              <p className="mt-2 font-display text-2xl font-semibold text-ink">{people === null || people === undefined ? t("levels.few") : people}</p>
              <p className="mt-1 text-xs text-slate">{t(`level.${level}.hint`)}</p>
            </div>
          );
        })}
      </CardBody>
    </Card>
  );
}

function PeopleCard({ people, onOpen }: { people: ProfileOverview["people"]; onOpen: (id: string) => void }) {
  const t = useTranslations("profiles");
  const [filter, setFilter] = useState<PeopleFilter>("all");
  const [search, setSearch] = useState("");
  const shown = useMemo(() => filterPeople(people, filter, search), [people, filter, search]);
  return (
    <Card>
      <CardHeader title={t("people.title")} description={t("people.hint")} />
      <CardBody className="flex flex-col gap-4">
        <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
          <Field label={t("people.search")}>{({ id }) => <Input id={id} value={search} onChange={(e) => setSearch(e.target.value)} />}</Field>
          <Field label={t("people.filter")}>
            {({ id }) => (
              <Select id={id} value={filter} onChange={(e) => setFilter(e.target.value as PeopleFilter)}>
                <option value="all">{t("people.all")}</option>
                <option value="at_risk">{t("people.atRisk")}</option>
                {LEVELS.map((l) => (
                  <option key={l} value={l}>
                    {t(`level.${l}.label`)}
                  </option>
                ))}
              </Select>
            )}
          </Field>
        </div>
        {shown.length === 0 ? (
          <EmptyState title={t("people.empty")} />
        ) : (
          <div className="overflow-x-auto">
            <Table>
              <thead>
                <Tr>
                  <Th>{t("people.name")}</Th>
                  <Th>{t("people.level")}</Th>
                  <Th>{t("people.topInterest")}</Th>
                  <Th>{t("people.activeDays")}</Th>
                  <Th>
                    <span className="sr-only">{t("people.open")}</span>
                  </Th>
                </Tr>
              </thead>
              <tbody>
                {shown.map((p) => (
                  <Tr key={p.user_id} data-testid={`person-${p.user_id}`}>
                    <Td>
                      <p className="font-medium text-ink">{p.full_name}</p>
                      <p className="text-xs text-slate">{[p.job_title, p.location].filter(Boolean).join(" · ")}</p>
                    </Td>
                    <Td>
                      <span className="flex flex-wrap gap-1">
                        <Badge tone={levelTone(p.level)}>{t(`level.${p.level}.label`)}</Badge>
                        {p.drop_off_risk === "high" ? <Badge tone="coral">{t("risk.high")}</Badge> : null}
                      </span>
                    </Td>
                    <Td>{p.personalized ? (p.top_interest ?? t("people.notYet")) : <span className="text-slate">{t("people.optedOut")}</span>}</Td>
                    <Td>{p.active_days_28}</Td>
                    <Td className="text-end">
                      <Button size="sm" variant="secondary" onClick={() => onOpen(p.user_id)}>
                        {t("people.open")}
                      </Button>
                    </Td>
                  </Tr>
                ))}
              </tbody>
            </Table>
          </div>
        )}
      </CardBody>
    </Card>
  );
}

function ProfileDialog({ userId, onClose }: { userId: string | null; onClose: () => void }) {
  const t = useTranslations("profiles");
  const query = useProfile(userId);
  const p = query.data;
  return (
    <Dialog
      open={Boolean(userId)}
      onClose={onClose}
      size="lg"
      title={p ? p.person.full_name : t("detail.loading")}
      description={p ? [p.person.job_title, p.person.location].filter(Boolean).join(" · ") || undefined : undefined}
      footer={<Button onClick={onClose}>{t("detail.close")}</Button>}
    >
      {query.isPending ? <SkeletonRows rows={5} /> : null}
      {query.isError ? <ErrorNotice error={query.error} /> : null}
      {p ? <ProfileBody profile={p} /> : null}
    </Dialog>
  );
}

function Section({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <section className="flex flex-col gap-2">
      <h3 className="font-display text-sm font-semibold text-ink">{title}</h3>
      {children}
    </section>
  );
}

function Bar({ value }: { value: number }) {
  return (
    <span className="block h-1.5 w-full overflow-hidden rounded-full bg-surface-muted" aria-hidden>
      <span className="block h-full rounded-full bg-ink" style={{ width: `${Math.max(0, Math.min(100, value))}%` }} />
    </span>
  );
}

function PreferenceList({ pref, group }: { pref: ProfilePreference; group: "length" | "style" }) {
  const t = useTranslations("profiles");
  const buckets = shownBuckets(pref);
  if (buckets.length === 0) return <p className="text-sm text-slate">{t("detail.notEnough")}</p>;
  return (
    <ul className="flex flex-col gap-2">
      {buckets.map((b) => (
        <li key={b.key} className="text-sm">
          <div className="flex items-center justify-between gap-2">
            <span className="text-ink">
              {t(`${group}.${b.key}` as never)}
              {pref.preferred === b.key ? <Badge tone="mint" className="ms-2">{t("detail.preferred")}</Badge> : null}
            </span>
            <span className="text-xs text-slate">{t("detail.finishes", { pct: Math.round(b.completion_rate * 100), n: b.starts })}</span>
          </div>
          <Bar value={b.completion_rate * 100} />
        </li>
      ))}
    </ul>
  );
}

function ProfileBody({ profile }: { profile: LearnerProfile }) {
  const t = useTranslations("profiles");
  const e = profile.engagement;
  const day = busiestWeekday(profile.rhythm.weekdays);
  return (
    <div className="flex flex-col gap-6" data-testid="profile-body">
      <p className="rounded-[10px] bg-paper px-3 py-2 text-xs text-slate">{t("detail.purpose")}</p>

      <Section title={t("detail.engagement")}>
        <div className="flex flex-wrap items-center gap-2">
          <Badge tone={levelTone(e.level)}>{t(`level.${e.level}.label`)}</Badge>
          <Badge tone={riskTone(e.drop_off_risk)}>{t(`risk.${e.drop_off_risk}`)}</Badge>
          <span className="text-sm text-slate">{t("detail.activity", { days: e.active_days_28, minutes: Math.round(e.minutes_28), streak: e.streak_current })}</span>
        </div>
      </Section>

      {!profile.personalized ? (
        <p className="text-sm text-slate" data-testid="profile-opted-out">{t("detail.optedOut")}</p>
      ) : !hasEvidence(profile) ? (
        <p className="text-sm text-slate">{t("detail.tooEarly", { n: profile.evidence.signals })}</p>
      ) : (
        <>
          <p className="text-xs text-slate">{t("detail.evidence", { n: profile.evidence.signals, days: profile.evidence.window_days, confidence: t(`confidence.${profile.evidence.confidence}`) })}</p>

          <Section title={t("detail.interests")}>
            {profile.interests.length === 0 ? (
              <p className="text-sm text-slate">{t("detail.notEnough")}</p>
            ) : (
              <ul className="flex flex-col gap-2">
                {profile.interests.map((i) => (
                  <li key={i.topic_id} className="text-sm">
                    <div className="flex items-center justify-between gap-2">
                      <span className="text-ink">{i.name}</span>
                      <Badge tone={i.chosen === "follow" ? "mint" : "outline"}>{i.chosen ? t(`detail.chosen.${i.chosen}`) : t("detail.inferred")}</Badge>
                    </div>
                    {i.chosen === "mute" ? null : <Bar value={i.interest} />}
                  </li>
                ))}
              </ul>
            )}
            {profile.tags.length > 0 ? (
              <p className="flex flex-wrap gap-1">
                {profile.tags.map((tag) => (
                  <Badge key={tag.tag} tone="outline">{tag.tag}</Badge>
                ))}
              </p>
            ) : null}
          </Section>

          <div className="grid grid-cols-1 gap-6 sm:grid-cols-2">
            <Section title={t("detail.length")}>
              <PreferenceList pref={profile.length} group="length" />
            </Section>
            <Section title={t("detail.style")}>
              <PreferenceList pref={profile.style} group="style" />
            </Section>
          </div>

          <Section title={t("detail.rhythm")}>
            {profile.rhythm.daypart ? (
              <p className="text-sm text-ink">
                {t("detail.rhythmLine", {
                  daypart: t(`daypart.${profile.rhythm.daypart}`),
                  hour: hourLabel(profile.rhythm.best_hour ?? 0),
                })}
                {day === null ? null : ` ${t("detail.busiestDay", { day: t(`weekday.${day}` as never) })}`}
              </p>
            ) : (
              <p className="text-sm text-slate">{t("detail.notEnough")}</p>
            )}
          </Section>

          {profile.traits.length > 0 ? (
            <Section title={t("detail.traits")}>
              <ul className="flex flex-col gap-1 text-sm text-ink">
                {profile.traits.map((trait) => (
                  <li key={trait}>
                    <span className="font-medium">{t(`trait.${trait}.label`)}</span> <span className="text-slate">{t(`trait.${trait}.hint`)}</span>
                  </li>
                ))}
              </ul>
            </Section>
          ) : null}

          <Section title={t("detail.mastery")}>
            {profile.mastery.length === 0 ? (
              <p className="text-sm text-slate">{t("detail.notEnough")}</p>
            ) : (
              <ul className="flex flex-wrap gap-2">
                {profile.mastery.map((m) => (
                  <li key={m.topic_id} className="flex items-center gap-2 rounded-[10px] border border-line px-3 py-1.5 text-sm">
                    <span className="text-ink">{m.name}</span>
                    <Badge tone={m.level === "strong" ? "mint" : m.level === "solid" ? "ink" : "neutral"}>{t(`mastery.${m.level}`)}</Badge>
                  </li>
                ))}
              </ul>
            )}
          </Section>

          {profile.suggestions.length > 0 ? (
            <Section title={t("detail.suggestions")}>
              <ul className="flex flex-col gap-1 text-sm">
                {profile.suggestions.map((s) => (
                  <li key={s.reel_id}>
                    <span className="text-ink">{s.title}</span> <span className="text-slate">· {s.topic}</span>
                  </li>
                ))}
              </ul>
            </Section>
          ) : null}
        </>
      )}

      <DecisionStyleSection profile={profile} />
    </div>
  );
}

/** How someone tends to choose in decision reels: six two-pole bars. A description, never a score. */
function DecisionStyleSection({ profile }: { profile: LearnerProfile }) {
  const t = useTranslations("profiles.decision");
  const state = decisionStyleState(profile);
  if (state === "hidden") return null;
  return (
    <div data-testid="decision-style">
      <Section title={t("title")}>
        {state === "off" ? (
          <p className="text-sm text-slate">{t("off")}</p>
        ) : state === "not_enough" ? (
          <p className="text-sm text-slate">{t("notEnough")}</p>
        ) : (
          <DecisionAxes style={profile.decision_style!} />
        )}
        {state === "off" ? null : (
          <p role="note" className="rounded-[10px] border border-line bg-paper px-3 py-2 text-xs text-ink">
            {t("notice")}
          </p>
        )}
      </Section>
    </div>
  );
}

function DecisionAxes({ style }: { style: DecisionStyle }) {
  const t = useTranslations("profiles.decision");
  const tt = useTranslations("studio.editor.decision.trait");
  return (
    <>
      <p className="text-xs text-slate">
        {t("basedOn", { n: style.decisions })}
        {style.style ? ` ${t("strongest", { trait: tt(style.style) })}` : ""}
      </p>
      <ul className="flex flex-col gap-3">
        {style.axes.map((axis) => {
          const lean = leanTrait(axis);
          const position = axisPosition(axis.position);
          return (
            <li key={axis.axis} className="text-sm" data-testid={`axis-${axis.axis}`}>
              <div className="flex flex-wrap items-center justify-between gap-2">
                <span className="font-medium text-ink">{t(`axis.${axis.axis}`)}</span>
                <span className="text-xs text-slate">
                  {lean ? t("leans", { trait: tt(lean) }) : t("balanced")} · {t("choices", { n: axis.choices })}
                </span>
              </div>
              <div className="mt-1 flex items-center gap-2 text-xs text-slate">
                <span className={lean === axis.low ? "font-medium text-ink" : undefined}>{tt(axis.low)}</span>
                <span
                  role="meter"
                  aria-valuemin={0}
                  aria-valuemax={100}
                  aria-valuenow={position}
                  aria-label={t("axisLabel", { axis: t(`axis.${axis.axis}`), low: tt(axis.low), high: tt(axis.high) })}
                  className="relative block h-1.5 flex-1 rounded-full bg-surface-muted"
                >
                  <span aria-hidden className="absolute start-1/2 top-1/2 h-3 w-px -translate-y-1/2 bg-line" />
                  <span aria-hidden className="absolute top-1/2 size-3 -translate-y-1/2 rounded-full border-2 border-surface bg-ink" style={{ insetInlineStart: `calc(${position}% - 0.375rem)` }} />
                </span>
                <span className={lean === axis.high ? "font-medium text-ink" : undefined}>{tt(axis.high)}</span>
              </div>
            </li>
          );
        })}
      </ul>
    </>
  );
}
