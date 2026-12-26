"use client";

import { useLocale, useTranslations } from "next-intl";
import { useRouter, useSearchParams } from "next/navigation";
import { useEffect, useRef, useState } from "react";
import { useCancelOrder, useInstallPack, usePacks, usePlaceOrder, useRefreshOrder } from "@/lib/api/hooks/packs";
import type { AvailablePack, PackInstallResult, PackOrder } from "@/lib/api/types";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardBody } from "@/components/ui/card";
import { Dialog } from "@/components/ui/dialog";
import { EmptyState } from "@/components/ui/empty-state";
import { ErrorNotice } from "@/components/ui/error-notice";
import { PageHeader } from "@/components/ui/page-header";
import { SkeletonRows } from "@/components/ui/skeleton";
import { useToast } from "@/components/ui/toast";
import { formatMoney, packName, packState } from "./logic/packs";

/** Ready-made topic packs a company can copy in. Every reel arrives in review. */
export function PacksView() {
  const t = useTranslations("packs");
  const tc = useTranslations("common");
  const locale = useLocale();
  const query = usePacks();
  const install = useInstallPack();
  const [confirming, setConfirming] = useState<AvailablePack | null>(null);
  const [results, setResults] = useState<Record<string, PackInstallResult>>({});
  const router = useRouter();
  const params = useSearchParams();
  const { toast } = useToast();
  const place = usePlaceOrder();
  const refresh = useRefreshOrder();
  const cancel = useCancelOrder();
  /** What the last look at an order found, by pack: shown on the pack's card. */
  const [notices, setNotices] = useState<Record<string, string>>({});
  const noteOrder = (order: PackOrder) =>
    setNotices((n) => ({
      ...n,
      [order.pack_id]: order.status === "paid" ? t("order.paid") : order.status === "pending" ? t("order.stillPending") : t("order.closed", { status: t(`statuses.${order.status}`) }),
    }));

  // Back from the payment page: the address names the order, and the provider is asked what happened.
  const returned = params.get("order");
  const checked = useRef(false);
  useEffect(() => {
    if (!returned || checked.current) return;
    checked.current = true;
    refresh.mutate(returned, { onSuccess: noteOrder, onSettled: () => router.replace("/packs") });
    // eslint-disable-next-line react-hooks/exhaustive-deps -- runs once for the order named in the address
  }, [returned]);

  const buy = (pack: AvailablePack, method: "online" | "bank_transfer") =>
    place.mutate(
      { packId: pack.id, method, returnUrl: method === "online" ? `${window.location.origin}/packs` : undefined },
      {
        onSuccess: (order) => {
          if (method === "online" && order.checkout_url) window.location.assign(order.checkout_url);
        },
      },
    );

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
              const state = packState(pack);
              const buying = place.isPending && place.variables?.packId === pack.id;
              return (
                <li key={pack.id}>
                  <Card className="h-full" data-testid={`pack-${pack.slug}`}>
                    <CardBody className="flex h-full flex-col gap-3">
                      <div className="flex flex-wrap items-start justify-between gap-3">
                        <div className="min-w-0">
                          <h2 className="font-display text-[15px] font-semibold text-ink">{packName(pack, locale)}</h2>
                          {pack.description ? <p className="mt-1 text-[13px] text-slate">{pack.description}</p> : null}
                        </div>
                        {pack.installed_at ? <Badge tone="mint">{t("installed")}</Badge> : pack.price_halalas > 0 && pack.entitled ? <Badge tone="mint">{t("bought")}</Badge> : null}
                      </div>
                      <div className="flex flex-wrap items-center gap-1.5 text-xs text-slate">
                        <span>{t("counts", { topics: pack.topic_count, reels: pack.reel_count })}</span>
                        {pack.languages.map((l) => (
                          <Badge key={l} tone="outline">
                            {tc.has(`languages.${l}`) ? tc(`languages.${l}` as never) : l}
                          </Badge>
                        ))}
                      </div>
                      <p className="text-sm text-ink" data-testid="pack-price">
                        {pack.price_halalas === 0 ? (
                          t("free")
                        ) : (
                          <>
                            <span className="font-medium">{t("total", { amount: formatMoney(pack.total_halalas, pack.currency, locale) })}</span>
                            <span className="text-slate">
                              {" · "}
                              {t("price", { amount: formatMoney(pack.price_halalas, pack.currency, locale) })}
                              {" · "}
                              {t("vat", { amount: formatMoney(pack.vat_halalas, pack.currency, locale) })}
                            </span>
                          </>
                        )}
                      </p>
                      {state === "ordered" && pack.order ? (
                        <div className="flex flex-col gap-2 rounded-[10px] bg-paper px-3 py-2.5 text-sm text-ink" data-testid="pack-order">
                          <p className="font-medium">
                            {t("order.title", { reference: pack.order.reference })} · {t("order.totalDue", { amount: formatMoney(pack.order.total_halalas, pack.order.currency, locale) })}
                          </p>
                          {pack.order.method === "online" ? (
                            <p className="text-slate">{t("order.card")}</p>
                          ) : (
                            <>
                              <p className="text-slate">{t("order.transfer", { reference: pack.order.reference })}</p>
                              {pack.order.bank_details ? (
                                <p>
                                  <span className="text-slate">{t("order.bankDetails")}: </span>
                                  <span dir="auto" className="whitespace-pre-line">
                                    {pack.order.bank_details}
                                  </span>
                                </p>
                              ) : (
                                <p className="text-slate">{t("order.noBankDetails")}</p>
                              )}
                            </>
                          )}
                          <div className="flex flex-wrap gap-2 pt-1">
                            {pack.order.method === "online" ? (
                              <>
                                {pack.order.checkout_url ? (
                                  <Button size="sm" variant="primary" onClick={() => window.location.assign(pack.order!.checkout_url!)}>
                                    {t("order.openPage")}
                                  </Button>
                                ) : null}
                                <Button size="sm" loading={refresh.isPending && refresh.variables === pack.order.id} onClick={() => refresh.mutate(pack.order!.id, { onSuccess: noteOrder })}>
                                  {t("order.check")}
                                </Button>
                              </>
                            ) : null}
                            <Button
                              size="sm"
                              variant="quiet"
                              loading={cancel.isPending && cancel.variables === pack.order.id}
                              onClick={() => cancel.mutate(pack.order!.id, { onSuccess: (o) => (o.status === "cancelled" ? toast({ title: t("order.cancelled"), tone: "success" }) : noteOrder(o)) })}
                            >
                              {t("order.cancel")}
                            </Button>
                          </div>
                        </div>
                      ) : null}
                      <div className="mt-auto flex flex-wrap items-center gap-2 pt-1">
                        {state === "installed" ? (
                          <p className="text-sm text-slate">{t("installedOn", { date: dateFormat.format(new Date(pack.installed_at!)) })}</p>
                        ) : state === "install" ? (
                          <Button variant="primary" onClick={() => setConfirming(pack)}>
                            {t("install")}
                          </Button>
                        ) : state === "buy" ? (
                          <>
                            {pack.online_payment ? (
                              <Button variant="primary" loading={buying && place.variables?.method === "online"} onClick={() => buy(pack, "online")}>
                                {t("payByCard")}
                              </Button>
                            ) : null}
                            <Button variant={pack.online_payment ? "secondary" : "primary"} loading={buying && place.variables?.method === "bank_transfer"} onClick={() => buy(pack, "bank_transfer")}>
                              {t("payByTransfer")}
                            </Button>
                          </>
                        ) : null}
                      </div>
                      {state === "buy" || state === "ordered" ? <p className="text-xs text-slate">{t("requestNote")}</p> : null}
                      {notices[pack.id] ? (
                        <p role="status" className="rounded-[10px] bg-mint-soft px-3 py-2 text-sm text-ink" data-testid="pack-notice">
                          {notices[pack.id]}
                        </p>
                      ) : null}
                      {place.error && place.variables?.packId === pack.id ? <ErrorNotice error={place.error} /> : null}
                      {(refresh.error && refresh.variables === pack.order?.id) || (cancel.error && cancel.variables === pack.order?.id) ? <ErrorNotice error={(refresh.error ?? cancel.error)!} /> : null}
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
