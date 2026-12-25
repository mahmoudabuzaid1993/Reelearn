"use client";

import Link from "next/link";
import { useLocale, useTranslations } from "next-intl";
import { useRouter } from "next/navigation";
import { useMemo, useState } from "react";
import { useReels } from "@/lib/api/hooks/reels";
import { useDeleteSeries, useSeries, useSetSeriesReels, useUpdateSeries } from "@/lib/api/hooks/series";
import type { Series } from "@/lib/api/types";
import { formatDuration } from "@/lib/format";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardBody, CardHeader } from "@/components/ui/card";
import { Dialog } from "@/components/ui/dialog";
import { EmptyState } from "@/components/ui/empty-state";
import { ErrorNotice } from "@/components/ui/error-notice";
import { Field } from "@/components/ui/field";
import { Checkbox, Input, Textarea } from "@/components/ui/input";
import { PageHeader } from "@/components/ui/page-header";
import { SkeletonRows } from "@/components/ui/skeleton";
import { useToast } from "@/components/ui/toast";
import { STATUS_TONE } from "@/features/library/library-view";
import { addReels, canPublishSeries, MAX_SERIES_REELS, MIN_PUBLISHED_REELS, move, roomLeft, seriesTone } from "./logic/series";

export function SeriesEditor({ seriesId }: { seriesId: string }) {
  const query = useSeries(seriesId);
  if (query.isPending) return <SkeletonRows rows={8} />;
  if (query.isError) return <ErrorNotice error={query.error} onRetry={() => void query.refetch()} />;
  return <Editor series={query.data} />;
}

function Editor({ series }: { series: Series }) {
  const t = useTranslations("series");
  const tl = useTranslations("library");
  const locale = useLocale();
  const router = useRouter();
  const { toast } = useToast();
  const update = useUpdateSeries();
  const setReels = useSetSeriesReels();
  const remove = useDeleteSeries();
  const [picking, setPicking] = useState(false);
  const [deleting, setDeleting] = useState(false);

  const reels = series.reels ?? [];
  const ids = reels.map((r) => r.reel_id);
  const busy = update.isPending || setReels.isPending;
  const saveOrder = (next: string[]) => setReels.mutate({ id: series.id, reelIds: next });
  const setStatus = (status: Series["status"], done: string) =>
    update.mutate({ id: series.id, body: { status } }, { onSuccess: () => toast({ title: done, tone: "success" }) });

  return (
    <>
      <PageHeader
        eyebrow={
          <Link href="/series" className="underline-offset-2 hover:underline">
            {t("title")}
          </Link>
        }
        title={locale === "ar" && series.title_ar ? series.title_ar : series.title}
        description={
          <span className="flex flex-wrap items-center gap-2" data-testid="series-status">
            <Badge tone={seriesTone(series.status)}>{t(`statuses.${series.status}`)}</Badge>
            <span>{t("counts", { reels: series.reel_count, published: series.published_count })}</span>
          </span>
        }
        actions={
          <>
            {series.status === "draft" ? (
              <Button variant="primary" loading={update.isPending && update.variables?.body.status === "published"} onClick={() => setStatus("published", t("publishedToast"))}>
                {t("publish")}
              </Button>
            ) : (
              <Button loading={update.isPending && update.variables?.body.status === "draft"} onClick={() => setStatus("draft", t("draftToast"))}>
                {series.status === "published" ? t("unpublish") : t("backToDraft")}
              </Button>
            )}
            {series.status !== "archived" ? (
              <Button loading={update.isPending && update.variables?.body.status === "archived"} onClick={() => setStatus("archived", t("archivedToast"))}>
                {t("archive")}
              </Button>
            ) : null}
            <Button variant="quiet" onClick={() => setDeleting(true)}>
              {t("delete")}
            </Button>
          </>
        }
      />
      <div className="flex flex-col gap-4">
        {series.status === "draft" && !canPublishSeries(series) ? (
          <p className="rounded-[10px] border border-line bg-surface px-4 py-2 text-sm text-slate" data-testid="series-publish-hint">
            {t("publishHint", { min: MIN_PUBLISHED_REELS, n: series.published_count })}
          </p>
        ) : null}
        {update.error ? <ErrorNotice error={update.error} /> : null}

        <DetailsCard key={`${series.title}|${series.title_ar ?? ""}|${series.description ?? ""}`} series={series} />

        <Card>
          <CardHeader
            title={t("reelsTitle")}
            description={t("reelsHint", { max: MAX_SERIES_REELS })}
            actions={
              <Button size="sm" variant="secondary" disabled={roomLeft(ids) === 0} onClick={() => setPicking(true)}>
                {t("addReels")}
              </Button>
            }
          />
          <CardBody className="flex flex-col gap-3">
            {reels.length === 0 ? (
              <EmptyState title={t("noReels")} description={t("noReelsHint")} />
            ) : (
              <ol className="flex flex-col divide-y divide-line" data-testid="series-reels">
                {reels.map((r, i) => (
                  <li key={r.reel_id} className="flex flex-wrap items-center justify-between gap-3 py-2.5">
                    <div className="flex min-w-0 items-center gap-3">
                      <span className="w-6 shrink-0 text-end text-sm tabular-nums text-slate">{i + 1}</span>
                      <div className="min-w-0">
                        <p className="flex flex-wrap items-center gap-2">
                          <Link href={`/studio/reels/${r.reel_id}`} className="font-medium text-ink underline-offset-2 hover:underline">
                            {r.title}
                          </Link>
                          <Badge tone={STATUS_TONE[r.status]}>{tl(`statuses.${r.status}`)}</Badge>
                          {r.format === "decision" ? <Badge tone="ink">{tl("decisionBadge")}</Badge> : null}
                        </p>
                        <p className="text-xs text-slate">
                          {r.topic_name} · {formatDuration(r.duration_ms)}
                        </p>
                      </div>
                    </div>
                    <div className="flex shrink-0 gap-1">
                      <Button size="sm" disabled={i === 0 || busy} aria-label={t("moveUp", { title: r.title })} onClick={() => saveOrder(move(ids, i, -1))}>
                        <span aria-hidden>↑</span>
                      </Button>
                      <Button size="sm" disabled={i === reels.length - 1 || busy} aria-label={t("moveDown", { title: r.title })} onClick={() => saveOrder(move(ids, i, 1))}>
                        <span aria-hidden>↓</span>
                      </Button>
                      <Button size="sm" disabled={busy} aria-label={t("removeReel", { title: r.title })} onClick={() => saveOrder(ids.filter((id) => id !== r.reel_id))}>
                        {t("remove")}
                      </Button>
                    </div>
                  </li>
                ))}
              </ol>
            )}
            {setReels.error ? <ErrorNotice error={setReels.error} /> : null}
          </CardBody>
        </Card>
      </div>

      {picking ? (
        <ReelPicker
          current={ids}
          saving={setReels.isPending}
          onClose={() => setPicking(false)}
          onAdd={(added) => setReels.mutate({ id: series.id, reelIds: addReels(ids, added) }, { onSettled: () => setPicking(false) })}
        />
      ) : null}

      <Dialog
        open={deleting}
        onClose={() => setDeleting(false)}
        title={t("deleteTitle", { title: series.title })}
        description={t("deleteHint")}
        footer={
          <>
            <Button onClick={() => setDeleting(false)}>{t("keep")}</Button>
            <Button
              variant="secondary"
              loading={remove.isPending}
              onClick={() =>
                remove.mutate(series.id, {
                  onSuccess: () => {
                    toast({ title: t("deletedToast"), tone: "success" });
                    router.push("/series");
                  },
                })
              }
            >
              {t("deleteConfirm")}
            </Button>
          </>
        }
      >
        {remove.error ? <ErrorNotice error={remove.error} /> : <p className="text-sm text-slate">{t("deleteBody")}</p>}
      </Dialog>
    </>
  );
}

function DetailsCard({ series }: { series: Series }) {
  const t = useTranslations("series");
  const tc = useTranslations("common");
  const tv = useTranslations("validation");
  const { toast } = useToast();
  const update = useUpdateSeries();
  const [title, setTitle] = useState(series.title);
  const [titleAr, setTitleAr] = useState(series.title_ar ?? "");
  const [description, setDescription] = useState(series.description ?? "");
  const missing = !title.trim();
  const dirty = title !== series.title || titleAr !== (series.title_ar ?? "") || description !== (series.description ?? "");
  return (
    <Card>
      <CardHeader title={t("details")} />
      <CardBody>
        <form
          noValidate
          className="grid grid-cols-1 gap-3 sm:grid-cols-2"
          onSubmit={(e) => {
            e.preventDefault();
            if (missing) return;
            // An empty Arabic title or description clears it on the server.
            update.mutate({ id: series.id, body: { title: title.trim(), title_ar: titleAr.trim(), description: description.trim() } }, { onSuccess: () => toast({ title: t("savedToast"), tone: "success" }) });
          }}
        >
          <Field label={t("fields.title")} required error={missing ? tv("required") : null}>
            {({ id, describedBy, invalid }) => <Input id={id} aria-describedby={describedBy} aria-invalid={invalid} maxLength={120} value={title} onChange={(e) => setTitle(e.target.value)} />}
          </Field>
          <Field label={t("fields.titleAr")}>{({ id }) => <Input id={id} dir="rtl" lang="ar" maxLength={120} value={titleAr} onChange={(e) => setTitleAr(e.target.value)} />}</Field>
          <Field label={t("fields.description")} className="sm:col-span-2">
            {({ id }) => <Textarea id={id} value={description} onChange={(e) => setDescription(e.target.value)} />}
          </Field>
          <div className="flex flex-col gap-3 sm:col-span-2">
            {update.error ? <ErrorNotice error={update.error} /> : null}
            <Button type="submit" variant="secondary" className="self-start" disabled={!dirty || missing} loading={update.isPending}>
              {tc("save")}
            </Button>
          </div>
        </form>
      </CardBody>
    </Card>
  );
}

function ReelPicker({ current, saving, onClose, onAdd }: { current: string[]; saving: boolean; onClose: () => void; onAdd: (ids: string[]) => void }) {
  const t = useTranslations("series.picker");
  const tl = useTranslations("library");
  const tc = useTranslations("common");
  const library = useReels({});
  const [q, setQ] = useState("");
  const [picked, setPicked] = useState<string[]>([]);
  const room = roomLeft(current);
  const shown = useMemo(() => {
    const needle = q.trim().toLowerCase();
    return (library.data?.items ?? []).filter((r) => !current.includes(r.id) && r.status !== "archived" && r.status !== "rejected" && (!needle || r.title.toLowerCase().includes(needle) || (r.topic.name ?? "").toLowerCase().includes(needle)));
  }, [library.data, current, q]);
  return (
    <Dialog
      open
      onClose={onClose}
      size="lg"
      title={t("title")}
      description={t("hint")}
      footer={
        <>
          <Button onClick={onClose}>{tc("cancel")}</Button>
          <Button variant="primary" disabled={picked.length === 0} loading={saving} onClick={() => onAdd(picked)}>
            {t("add", { n: picked.length })}
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-3">
        <Field label={t("search")}>{({ id }) => <Input id={id} type="search" value={q} onChange={(e) => setQ(e.target.value)} />}</Field>
        {library.isPending ? <SkeletonRows rows={4} /> : null}
        {library.isError ? <ErrorNotice error={library.error} onRetry={() => void library.refetch()} /> : null}
        {library.data ? (
          shown.length === 0 ? (
            <p className="text-sm text-slate">{t("empty")}</p>
          ) : (
            <ul className="flex max-h-80 flex-col gap-2 overflow-y-auto">
              {shown.map((r) => {
                const on = picked.includes(r.id);
                return (
                  <li key={r.id} className="rounded-[10px] border border-line px-3 py-2">
                    <Checkbox
                      checked={on}
                      disabled={!on && picked.length >= room}
                      onChange={(e) => setPicked((p) => (e.target.checked ? [...p, r.id] : p.filter((x) => x !== r.id)))}
                      label={r.title}
                      description={
                        <span className="mt-1 flex flex-wrap items-center gap-1.5">
                          <span>{r.topic.name}</span>
                          <Badge tone={STATUS_TONE[r.status]}>{tl(`statuses.${r.status}`)}</Badge>
                          {r.format === "decision" ? <Badge tone="ink">{tl("decisionBadge")}</Badge> : null}
                        </span>
                      }
                    />
                  </li>
                );
              })}
            </ul>
          )
        ) : null}
        <p className="text-xs text-slate">{t("publishedOnly")}</p>
      </div>
    </Dialog>
  );
}
