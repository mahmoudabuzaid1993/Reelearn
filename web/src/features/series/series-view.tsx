"use client";

import Link from "next/link";
import { useLocale, useTranslations } from "next-intl";
import { useRouter } from "next/navigation";
import { useState } from "react";
import { useCreateSeries, useSeriesList } from "@/lib/api/hooks/series";
import { formatDateTime, formatNumber } from "@/lib/format";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Dialog } from "@/components/ui/dialog";
import { EmptyState } from "@/components/ui/empty-state";
import { ErrorNotice } from "@/components/ui/error-notice";
import { Field } from "@/components/ui/field";
import { Input, Textarea } from "@/components/ui/input";
import { PageHeader } from "@/components/ui/page-header";
import { SkeletonRows } from "@/components/ui/skeleton";
import { Table, Td, Th, Tr } from "@/components/ui/table";
import { seriesTone } from "./logic/series";

/** Ordered sets of reels, such as "First week in the store". */
export function SeriesView() {
  const t = useTranslations("series");
  const locale = useLocale();
  const query = useSeriesList();
  const [creating, setCreating] = useState(false);
  const newButton = (
    <Button variant="primary" onClick={() => setCreating(true)}>
      {t("new")}
    </Button>
  );
  return (
    <>
      <PageHeader title={t("title")} description={t("subtitle")} actions={newButton} />
      {query.isPending ? <SkeletonRows rows={4} /> : null}
      {query.isError ? <ErrorNotice error={query.error} onRetry={() => void query.refetch()} /> : null}
      {query.data ? (
        query.data.items.length === 0 ? (
          <EmptyState title={t("empty")} description={t("emptyHint")} action={newButton} />
        ) : (
          <Table>
            <thead>
              <tr>
                <Th>{t("name")}</Th>
                <Th>{t("status")}</Th>
                <Th className="text-end">{t("reels")}</Th>
                <Th className="text-end">{t("published")}</Th>
                <Th>{t("updated")}</Th>
              </tr>
            </thead>
            <tbody>
              {query.data.items.map((s) => (
                <Tr key={s.id} data-testid={`series-${s.id}`}>
                  <Td>
                    <Link href={`/series/${s.id}`} className="font-medium text-ink underline-offset-2 hover:underline">
                      {locale === "ar" && s.title_ar ? s.title_ar : s.title}
                    </Link>
                    {s.description ? <p className="max-w-md truncate text-xs text-slate">{s.description}</p> : null}
                  </Td>
                  <Td>
                    <Badge tone={seriesTone(s.status)}>{t(`statuses.${s.status}`)}</Badge>
                  </Td>
                  <Td className="text-end tabular-nums">{formatNumber(s.reel_count, locale)}</Td>
                  <Td className="text-end tabular-nums">{formatNumber(s.published_count, locale)}</Td>
                  <Td className="whitespace-nowrap text-slate">{formatDateTime(s.updated_at, locale)}</Td>
                </Tr>
              ))}
            </tbody>
          </Table>
        )
      ) : null}
      <CreateSeriesDialog open={creating} onClose={() => setCreating(false)} />
    </>
  );
}

function CreateSeriesDialog({ open, onClose }: { open: boolean; onClose: () => void }) {
  const t = useTranslations("series");
  const tc = useTranslations("common");
  const tv = useTranslations("validation");
  const router = useRouter();
  const create = useCreateSeries();
  const [title, setTitle] = useState("");
  const [titleAr, setTitleAr] = useState("");
  const [description, setDescription] = useState("");
  const [touched, setTouched] = useState(false);
  const close = () => {
    setTitle("");
    setTitleAr("");
    setDescription("");
    setTouched(false);
    create.reset();
    onClose();
  };
  const missing = !title.trim();
  const submit = () => {
    setTouched(true);
    if (missing) return;
    create.mutate(
      { title: title.trim(), title_ar: titleAr.trim() || undefined, description: description.trim() || undefined },
      {
        onSuccess: (series) => {
          close();
          router.push(`/series/${series.id}`);
        },
      },
    );
  };
  return (
    <Dialog
      open={open}
      onClose={close}
      title={t("create.title")}
      description={t("create.hint")}
      footer={
        <>
          <Button onClick={close}>{tc("cancel")}</Button>
          <Button variant="primary" loading={create.isPending} onClick={submit}>
            {tc("create")}
          </Button>
        </>
      }
    >
      <form
        noValidate
        className="flex flex-col gap-3"
        onSubmit={(e) => {
          e.preventDefault();
          submit();
        }}
      >
        <Field label={t("fields.title")} required error={touched && missing ? tv("required") : null}>
          {({ id, describedBy, invalid }) => <Input id={id} aria-describedby={describedBy} aria-invalid={invalid} maxLength={120} value={title} onChange={(e) => setTitle(e.target.value)} />}
        </Field>
        <Field label={t("fields.titleAr")}>{({ id }) => <Input id={id} dir="rtl" lang="ar" maxLength={120} value={titleAr} onChange={(e) => setTitleAr(e.target.value)} />}</Field>
        <Field label={t("fields.description")}>{({ id }) => <Textarea id={id} value={description} onChange={(e) => setDescription(e.target.value)} />}</Field>
        {create.error ? <ErrorNotice error={create.error} /> : null}
      </form>
    </Dialog>
  );
}
