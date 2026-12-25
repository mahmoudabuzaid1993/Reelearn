"use client";

import { useLocale, useTranslations } from "next-intl";
import { useState } from "react";
import { useInstallPack, usePacks } from "@/lib/api/hooks/packs";
import type { AvailablePack, PackInstallResult } from "@/lib/api/types";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardBody } from "@/components/ui/card";
import { Dialog } from "@/components/ui/dialog";
import { EmptyState } from "@/components/ui/empty-state";
import { ErrorNotice } from "@/components/ui/error-notice";
import { PageHeader } from "@/components/ui/page-header";
import { SkeletonRows } from "@/components/ui/skeleton";
import { packName } from "./logic/packs";

/** Ready-made topic packs a company can copy in. Every reel arrives in review. */
export function PacksView() {
  const t = useTranslations("packs");
  const tc = useTranslations("common");
  const locale = useLocale();
  const query = usePacks();
  const install = useInstallPack();
  const [confirming, setConfirming] = useState<AvailablePack | null>(null);
  const [results, setResults] = useState<Record<string, PackInstallResult>>({});
  const closeConfirm = () => {
    setConfirming(null);
    install.reset();
  };
  const dateFormat = new Intl.DateTimeFormat(locale === "ar" ? "ar-SA-u-ca-gregory" : "en-GB", { dateStyle: "medium" });

  return (
    <>
      <PageHeader title={t("title")} description={t("subtitle")} />
      {query.isPending ? <SkeletonRows rows={4} /> : null}
      {query.isError ? <ErrorNotice error={query.error} onRetry={() => void query.refetch()} /> : null}
      {query.data ? (
        query.data.items.length === 0 ? (
          <EmptyState title={t("empty")} description={t("emptyHint")} />
        ) : (
          <ul className="grid grid-cols-1 gap-4 lg:grid-cols-2">
            {query.data.items.map((pack) => {
              const result = results[pack.id];
              return (
                <li key={pack.id}>
                  <Card className="h-full" data-testid={`pack-${pack.slug}`}>
                    <CardBody className="flex h-full flex-col gap-3">
                      <div className="flex flex-wrap items-start justify-between gap-3">
                        <div className="min-w-0">
                          <h2 className="font-display text-[15px] font-semibold text-ink">{packName(pack, locale)}</h2>
                          {pack.description ? <p className="mt-1 text-[13px] text-slate">{pack.description}</p> : null}
                        </div>
                        {pack.installed_at ? <Badge tone="mint">{t("installed")}</Badge> : null}
                      </div>
                      <div className="flex flex-wrap items-center gap-1.5 text-xs text-slate">
                        <span>{t("counts", { topics: pack.topic_count, reels: pack.reel_count })}</span>
                        {pack.languages.map((l) => (
                          <Badge key={l} tone="outline">
                            {tc.has(`languages.${l}`) ? tc(`languages.${l}` as never) : l}
                          </Badge>
                        ))}
                      </div>
                      <div className="mt-auto flex flex-wrap items-center justify-between gap-3 pt-1">
                        {pack.installed_at ? (
                          <p className="text-sm text-slate">{t("installedOn", { date: dateFormat.format(new Date(pack.installed_at)) })}</p>
                        ) : (
                          <Button variant="primary" onClick={() => setConfirming(pack)}>
                            {t("install")}
                          </Button>
                        )}
                      </div>
                      {result ? (
                        <p role="status" className="rounded-[10px] bg-mint-soft px-3 py-2 text-sm text-ink">
                          {t("result", { topics: result.topics, reels: result.reels, series: result.series })}
                        </p>
                      ) : null}
                    </CardBody>
                  </Card>
                </li>
              );
            })}
          </ul>
        )
      ) : null}

      <Dialog
        open={Boolean(confirming)}
        onClose={closeConfirm}
        title={confirming ? t("confirm.title", { name: packName(confirming, locale) }) : ""}
        footer={
          <>
            <Button onClick={closeConfirm}>{tc("cancel")}</Button>
            <Button
              variant="primary"
              loading={install.isPending}
              onClick={() =>
                confirming &&
                install.mutate(confirming.id, {
                  onSuccess: (result) => {
                    setResults((r) => ({ ...r, [result.pack_id]: result }));
                    closeConfirm();
                  },
                })
              }
            >
              {t("confirm.install")}
            </Button>
          </>
        }
      >
        <div className="flex flex-col gap-3 text-sm text-ink">
          {confirming ? <p>{t("confirm.adds", { topics: confirming.topic_count, reels: confirming.reel_count })}</p> : null}
          <p className="rounded-[10px] bg-paper px-3 py-2 text-[13px] text-slate">{t("confirm.review")}</p>
          {install.error ? <ErrorNotice error={install.error} /> : null}
        </div>
      </Dialog>
    </>
  );
}
