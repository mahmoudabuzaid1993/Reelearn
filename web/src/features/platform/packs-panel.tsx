"use client";

import { useLocale, useTranslations } from "next-intl";
import { useMemo, useState } from "react";
import { usePlatformTenants } from "@/lib/api/hooks/ai";
import { useCancelOrderAsOperator, useCreatePack, useDeletePack, useMarkOrderPaid, usePlatformOrders, usePlatformPacks, useSetPackGrants, useUpdatePack } from "@/lib/api/hooks/packs";
import { useTenant } from "@/lib/api/hooks/tenant";
import { useTopics } from "@/lib/api/hooks/topics";
import type { Pack, PackOrder } from "@/lib/api/types";
import { formatNumber } from "@/lib/format";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardBody, CardHeader } from "@/components/ui/card";
import { Dialog } from "@/components/ui/dialog";
import { EmptyState } from "@/components/ui/empty-state";
import { ErrorNotice } from "@/components/ui/error-notice";
import { Field } from "@/components/ui/field";
import { Checkbox, Input, Switch, Textarea } from "@/components/ui/input";
import { SkeletonRows } from "@/components/ui/skeleton";
import { Table, Td, Th, Tr } from "@/components/ui/table";
import { useToast } from "@/components/ui/toast";
import { monthKey } from "@/features/ai/logic/ai";
import { formatMoney, nextPackStatus, orderTone, packName, packTone, parsePrice, priceInput, toggleId } from "@/features/packs/logic/packs";

/** Topic packs: ready-made content the operator publishes for companies to install. */
export function PacksPanel() {
  const t = useTranslations("platform.packs");
  const locale = useLocale();
  const { toast } = useToast();
  const query = usePlatformPacks();
  const update = useUpdatePack();
  const [creating, setCreating] = useState(false);
  const [granting, setGranting] = useState<Pack | null>(null);
  const [deleting, setDeleting] = useState<Pack | null>(null);
  const [pricing, setPricing] = useState<Pack | null>(null);

  return (
    <div className="flex flex-col gap-6">
    <Card>
      <CardHeader
        title={t("title")}
        description={t("hint")}
        actions={
          <Button size="sm" variant="primary" className="whitespace-nowrap" onClick={() => setCreating(true)}>
            {t("new")}
          </Button>
        }
      />
      <CardBody className="flex flex-col gap-3">
        {query.isPending ? (
          <SkeletonRows rows={3} />
        ) : query.isError ? (
          <ErrorNotice error={query.error} onRetry={() => void query.refetch()} />
        ) : query.data.items.length === 0 ? (
          <EmptyState title={t("empty")} />
        ) : (
          <Table>
            <thead>
              <Tr>
                <Th>{t("pack")}</Th>
                <Th>{t("status")}</Th>
                <Th>{t("openToAll")}</Th>
                <Th className="text-end">{t("granted")}</Th>
                <Th className="text-end">{t("installs")}</Th>
                <Th className="text-end">{t("price")}</Th>
                <Th />
              </Tr>
            </thead>
            <tbody>
              {query.data.items.map((pack) => {
                const next = nextPackStatus(pack.status);
                const changing = update.isPending && update.variables?.id === pack.id;
                return (
                  <Tr key={pack.id} data-testid={`platform-pack-${pack.slug}`}>
                    <Td>
                      <p className="font-medium text-ink">{packName(pack, locale)}</p>
                      <p className="text-xs text-slate">{t("counts", { topics: pack.topic_count, reels: pack.reel_count })}</p>
                    </Td>
                    <Td>
                      <Badge tone={packTone(pack.status)}>{t(`statuses.${pack.status}`)}</Badge>
                    </Td>
                    <Td>
                      <Switch
                        checked={pack.open_to_all}
                        disabled={changing}
                        label={<span className="text-slate">{pack.open_to_all ? t("yes") : t("no")}</span>}
                        ariaLabel={t("openToAllFor", { name: pack.name })}
                        onChange={(open) => update.mutate({ id: pack.id, body: { open_to_all: open } })}
                      />
                    </Td>
                    <Td className="text-end tabular-nums">{pack.open_to_all ? t("everyone") : formatNumber(pack.granted_to.length, locale)}</Td>
                    <Td className="text-end tabular-nums">{formatNumber(pack.installs, locale)}</Td>
                    <Td className="whitespace-nowrap text-end tabular-nums" data-testid="pack-price">
                      {pack.price_halalas === 0 ? t("free") : formatMoney(pack.price_halalas, pack.currency, locale)}
                    </Td>
                    <Td>
                      <div className="flex flex-wrap justify-end gap-2">
                        <Button size="sm" onClick={() => setPricing(pack)}>
                          {t("setPrice")}
                        </Button>
                        <Button
                          size="sm"
                          variant={next === "published" ? "secondary" : "ghost"}
                          loading={changing && update.variables?.body.status !== undefined}
                          onClick={() => update.mutate({ id: pack.id, body: { status: next } }, { onSuccess: () => toast({ title: t(next === "published" ? "publishedToast" : "retiredToast"), tone: "success" }) })}
                        >
                          {t(next === "published" ? "publish" : "retire")}
                        </Button>
                        <Button size="sm" disabled={pack.open_to_all} onClick={() => setGranting(pack)}>
                          {t("companies")}
                        </Button>
                        <Button size="sm" variant="quiet" onClick={() => setDeleting(pack)}>
                          {t("delete")}
                        </Button>
                      </div>
                    </Td>
                  </Tr>
                );
              })}
            </tbody>
          </Table>
        )}
        {update.error ? <ErrorNotice error={update.error} /> : null}
      </CardBody>
      {creating ? <CreatePackDialog onClose={() => setCreating(false)} /> : null}
      {granting ? <GrantsDialog pack={granting} onClose={() => setGranting(null)} /> : null}
      {deleting ? <DeletePackDialog pack={deleting} onClose={() => setDeleting(null)} /> : null}
      {pricing ? <PriceDialog pack={pricing} onClose={() => setPricing(null)} /> : null}
    </Card>
    <OrdersCard />
    </div>
  );
}

function PriceDialog({ pack, onClose }: { pack: Pack; onClose: () => void }) {
  const t = useTranslations("platform.packs");
  const tc = useTranslations("common");
  const { toast } = useToast();
  const update = useUpdatePack();
  const [value, setValue] = useState(priceInput(pack.price_halalas));
  const [touched, setTouched] = useState(false);
  const halalas = parsePrice(value);
  const submit = () => {
    setTouched(true);
    if (halalas === null) return;
    update.mutate(
      { id: pack.id, body: { price_halalas: halalas } },
      {
        onSuccess: () => {
          toast({ title: t("priceSaved"), tone: "success" });
          onClose();
        },
      },
    );
  };
  return (
    <Dialog
      open
      onClose={onClose}
      title={t("priceFor", { name: pack.name })}
      footer={
        <>
          <Button onClick={onClose}>{tc("cancel")}</Button>
          <Button variant="primary" loading={update.isPending} onClick={submit}>
            {tc("save")}
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-3">
        <Field label={t("price")} hint={t("priceHint")} error={touched && halalas === null ? t("priceInvalid") : undefined}>
          {({ id, describedBy, invalid }) => (
            <Input id={id} dir="ltr" inputMode="decimal" aria-describedby={describedBy} aria-invalid={invalid} value={value} onChange={(e) => setValue(e.target.value)} />
          )}
        </Field>
        {update.error ? <ErrorNotice error={update.error} /> : null}
      </div>
    </Dialog>
  );
}

/** Every company's orders. A bank transfer is settled here, by a person who saw the money arrive. */
function OrdersCard() {
  const t = useTranslations("platform.packs.orders");
  const tp = useTranslations("packs");
  const locale = useLocale();
  const { toast } = useToast();
  const query = usePlatformOrders();
  const cancel = useCancelOrderAsOperator();
  const [marking, setMarking] = useState<PackOrder | null>(null);
  return (
    <Card data-testid="platform-orders">
      <CardHeader title={t("title")} description={t("hint")} />
      <CardBody className="flex flex-col gap-3">
        {query.isPending ? (
          <SkeletonRows rows={2} />
        ) : query.isError ? (
          <ErrorNotice error={query.error} onRetry={() => void query.refetch()} />
        ) : query.data.items.length === 0 ? (
          <EmptyState title={t("empty")} />
        ) : (
          <Table>
            <thead>
              <Tr>
                <Th>{t("company")}</Th>
                <Th>{t("pack")}</Th>
                <Th>{t("reference")}</Th>
                <Th>{t("method")}</Th>
                <Th className="text-end">{t("total")}</Th>
                <Th>{t("status")}</Th>
                <Th />
              </Tr>
            </thead>
            <tbody>
              {query.data.items.map((order) => (
                <Tr key={order.id} data-testid={`order-${order.reference}`}>
                  <Td className="font-medium">{order.tenant_name}</Td>
                  <Td>{order.pack_name}</Td>
                  <Td dir="ltr" className="tabular-nums">
                    {order.reference}
                  </Td>
                  <Td>{t(`methods.${order.method}`)}</Td>
                  <Td className="whitespace-nowrap text-end tabular-nums">{formatMoney(order.total_halalas, order.currency, locale)}</Td>
                  <Td>
                    <Badge tone={orderTone(order.status)}>{tp(`statuses.${order.status}`)}</Badge>
                  </Td>
                  <Td>
                    {order.status === "pending" ? (
                      <div className="flex flex-wrap justify-end gap-2">
                        <Button size="sm" variant="secondary" onClick={() => setMarking(order)}>
                          {t("markPaid")}
                        </Button>
                        <Button
                          size="sm"
                          variant="quiet"
                          loading={cancel.isPending && cancel.variables === order.id}
                          onClick={() => cancel.mutate(order.id, { onSuccess: () => toast({ title: t("cancelledToast"), tone: "success" }) })}
                        >
                          {t("cancel")}
                        </Button>
                      </div>
                    ) : null}
                  </Td>
                </Tr>
              ))}
            </tbody>
          </Table>
        )}
        {cancel.error ? <ErrorNotice error={cancel.error} /> : null}
      </CardBody>
      {marking ? <MarkPaidDialog order={marking} onClose={() => setMarking(null)} /> : null}
    </Card>
  );
}

function MarkPaidDialog({ order, onClose }: { order: PackOrder; onClose: () => void }) {
  const t = useTranslations("platform.packs.orders");
  const locale = useLocale();
  const { toast } = useToast();
  const mark = useMarkOrderPaid();
  const [note, setNote] = useState("");
  return (
    <Dialog
      open
      onClose={onClose}
      title={t("markTitle", { reference: order.reference })}
      footer={
        <>
          <Button onClick={onClose}>{t("keep")}</Button>
          <Button
            variant="primary"
            loading={mark.isPending}
            onClick={() =>
              mark.mutate(
                { orderId: order.id, note: note.trim() || undefined },
                {
                  onSuccess: () => {
                    toast({ title: t("paidToast"), tone: "success" });
                    onClose();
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
      <div className="flex flex-col gap-3">
        <p className="text-sm text-ink">{t("markBody", { company: order.tenant_name, pack: order.pack_name, amount: formatMoney(order.total_halalas, order.currency, locale) })}</p>
        <Field label={t("note")} hint={t("noteHint")}>
          {({ id, describedBy }) => <Input id={id} aria-describedby={describedBy} value={note} onChange={(e) => setNote(e.target.value)} maxLength={200} />}
        </Field>
        {mark.error ? <ErrorNotice error={mark.error} /> : null}
      </div>
    </Dialog>
  );
}

function CreatePackDialog({ onClose }: { onClose: () => void }) {
  const t = useTranslations("platform.packs.create");
  const tc = useTranslations("common");
  const tv = useTranslations("validation");
  const locale = useLocale();
  const { toast } = useToast();
  const tenant = useTenant();
  const topics = useTopics();
  const create = useCreatePack();
  const [name, setName] = useState("");
  const [nameAr, setNameAr] = useState("");
  const [description, setDescription] = useState("");
  const [topicIds, setTopicIds] = useState<string[]>([]);
  const [touched, setTouched] = useState(false);
  const noName = !name.trim();
  const noTopics = topicIds.length === 0;
  const submit = () => {
    setTouched(true);
    if (noName || noTopics || !tenant.data) return;
    create.mutate(
      { tenant_id: tenant.data.id, topic_ids: topicIds, name: name.trim(), name_ar: nameAr.trim() || undefined, description: description.trim() || undefined },
      {
        onSuccess: () => {
          toast({ title: t("done"), tone: "success" });
          onClose();
        },
      },
    );
  };
  return (
    <Dialog
      open
      onClose={onClose}
      title={t("title")}
      description={tenant.data ? t("hint", { company: tenant.data.name }) : undefined}
      footer={
        <>
          <Button onClick={onClose}>{tc("cancel")}</Button>
          <Button variant="primary" loading={create.isPending} disabled={!tenant.data} onClick={submit}>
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
        <Field label={t("name")} required error={touched && noName ? tv("required") : null}>
          {({ id, describedBy, invalid }) => <Input id={id} aria-describedby={describedBy} aria-invalid={invalid} maxLength={120} value={name} onChange={(e) => setName(e.target.value)} />}
        </Field>
        <Field label={t("nameAr")}>{({ id }) => <Input id={id} dir="rtl" lang="ar" maxLength={120} value={nameAr} onChange={(e) => setNameAr(e.target.value)} />}</Field>
        <Field label={t("description")}>{({ id }) => <Textarea id={id} value={description} onChange={(e) => setDescription(e.target.value)} />}</Field>
        <fieldset>
          <legend className="mb-1.5 text-[13px] font-medium text-ink">{t("topics")}</legend>
          {topics.isPending ? <SkeletonRows rows={2} /> : null}
          {topics.isError ? <ErrorNotice error={topics.error} onRetry={() => void topics.refetch()} /> : null}
          <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
            {(topics.data ?? []).map((topic) => (
              <Checkbox
                key={topic.id}
                label={locale === "ar" && topic.name_ar ? topic.name_ar : topic.name}
                description={t("topicReels", { n: topic.reel_counts.published ?? 0 })}
                checked={topicIds.includes(topic.id)}
                onChange={(e) => setTopicIds((ids) => toggleId(ids, topic.id, e.target.checked))}
              />
            ))}
          </div>
          {touched && noTopics ? (
            <p role="alert" className="mt-1 text-xs font-medium text-ink">
              {t("topicsRequired")}
            </p>
          ) : null}
        </fieldset>
        <p className="rounded-[10px] bg-paper px-3 py-2 text-xs text-slate">{t("recordings")}</p>
        {create.error ? <ErrorNotice error={create.error} /> : null}
      </form>
    </Dialog>
  );
}

function GrantsDialog({ pack, onClose }: { pack: Pack; onClose: () => void }) {
  const t = useTranslations("platform.packs.grants");
  const tc = useTranslations("common");
  const { toast } = useToast();
  const month = useMemo(() => monthKey(new Date(), 0), []);
  const tenants = usePlatformTenants(month);
  const save = useSetPackGrants();
  const [ids, setIds] = useState<string[]>(pack.granted_to);
  return (
    <Dialog
      open
      onClose={onClose}
      title={t("title", { name: pack.name })}
      description={t("hint")}
      footer={
        <>
          <Button onClick={onClose}>{tc("cancel")}</Button>
          <Button
            variant="primary"
            loading={save.isPending}
            onClick={() =>
              save.mutate(
                { id: pack.id, tenantIds: ids },
                {
                  onSuccess: () => {
                    toast({ title: t("saved"), tone: "success" });
                    onClose();
                  },
                },
              )
            }
          >
            {tc("save")}
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-3">
        {tenants.isPending ? <SkeletonRows rows={3} /> : null}
        {tenants.isError ? <ErrorNotice error={tenants.error} onRetry={() => void tenants.refetch()} /> : null}
        {tenants.data ? (
          tenants.data.tenants.length === 0 ? (
            <p className="text-sm text-slate">{t("empty")}</p>
          ) : (
            <div className="flex flex-col gap-2">
              {tenants.data.tenants.map((tenant) => (
                <Checkbox
                  key={tenant.id}
                  label={tenant.name}
                  description={<span dir="ltr">{tenant.slug}</span>}
                  checked={ids.includes(tenant.id)}
                  onChange={(e) => setIds((current) => toggleId(current, tenant.id, e.target.checked))}
                />
              ))}
            </div>
          )
        ) : null}
        {save.error ? <ErrorNotice error={save.error} /> : null}
      </div>
    </Dialog>
  );
}

function DeletePackDialog({ pack, onClose }: { pack: Pack; onClose: () => void }) {
  const t = useTranslations("platform.packs.remove");
  const { toast } = useToast();
  const remove = useDeletePack();
  return (
    <Dialog
      open
      onClose={onClose}
      title={t("title", { name: pack.name })}
      footer={
        <>
          <Button onClick={onClose}>{t("keep")}</Button>
          <Button
            variant="secondary"
            loading={remove.isPending}
            onClick={() =>
              remove.mutate(pack.id, {
                onSuccess: () => {
                  toast({ title: t("done"), tone: "success" });
                  onClose();
                },
              })
            }
          >
            {t("confirm")}
          </Button>
        </>
      }
    >
      {/* The server refuses when a company has installed the pack; its message says to retire it instead. */}
      {remove.error ? <ErrorNotice error={remove.error} /> : <p className="text-sm text-slate">{t("body")}</p>}
    </Dialog>
  );
}
