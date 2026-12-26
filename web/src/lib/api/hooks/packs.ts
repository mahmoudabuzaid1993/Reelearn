"use client";

import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "../client";
import { asPage, unwrap } from "../errors";
import { keys } from "@/lib/query/keys";
import type { Pack, Paths } from "../types";

type PackCreate = Paths["/platform/packs"]["post"]["requestBody"]["content"]["application/json"];
type PackPatch = Paths["/platform/packs/{pack_id}"]["patch"]["requestBody"]["content"]["application/json"];

/** Ready-made topic packs this company may install, and which it already has. */
export function usePacks() {
  return useQuery({ queryKey: keys.packs, queryFn: async () => asPage(unwrap(await api.GET("/admin/packs"))) });
}

export function useInstallPack() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: async (packId: string) => unwrap(await api.POST("/admin/packs/{pack_id}/install", { params: { path: { pack_id: packId } } })),
    onSuccess: () => {
      // A pack adds topics, reels in review and sometimes a series.
      void qc.invalidateQueries({ queryKey: keys.packs });
      void qc.invalidateQueries({ queryKey: keys.topics });
      void qc.invalidateQueries({ queryKey: ["reels"] });
      void qc.invalidateQueries({ queryKey: keys.series });
    },
  });
}

/** Every pack, for the people who run Reelearn. */
export function usePlatformPacks() {
  return useQuery({ queryKey: keys.platformPacks, queryFn: async () => asPage(unwrap(await api.GET("/platform/packs"))) });
}

function usePackMutation<TVars>(fn: (vars: TVars) => Promise<Pack | undefined>) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: fn,
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: keys.platformPacks });
      void qc.invalidateQueries({ queryKey: keys.packs });
    },
  });
}

export function useCreatePack() {
  return usePackMutation(async (body: PackCreate) => unwrap(await api.POST("/platform/packs", { body })));
}

export function useUpdatePack() {
  return usePackMutation(async ({ id, body }: { id: string; body: PackPatch }) =>
    unwrap(await api.PATCH("/platform/packs/{pack_id}", { params: { path: { pack_id: id } }, body })),
  );
}

export function useSetPackGrants() {
  return usePackMutation(async ({ id, tenantIds }: { id: string; tenantIds: string[] }) =>
    unwrap(await api.PUT("/platform/packs/{pack_id}/grants", { params: { path: { pack_id: id } }, body: { tenant_ids: tenantIds } })),
  );
}

export function useDeletePack() {
  return usePackMutation(async (id: string) => {
    unwrap(await api.DELETE("/platform/packs/{pack_id}", { params: { path: { pack_id: id } } }));
    return undefined;
  });
}

// ---------------------------------------------------------------- buying a pack

function useOrderMutation<TVars, TOut>(fn: (vars: TVars) => Promise<TOut>) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: fn,
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: keys.packs });
      void qc.invalidateQueries({ queryKey: keys.packOrders });
      void qc.invalidateQueries({ queryKey: keys.platformPackOrders });
      void qc.invalidateQueries({ queryKey: keys.platformPacks });
    },
  });
}

/** Order a priced pack: by card (the answer carries the payment page) or by bank transfer. */
export function usePlaceOrder() {
  return useOrderMutation(async ({ packId, method, returnUrl }: { packId: string; method: "online" | "bank_transfer"; returnUrl?: string }) =>
    unwrap(await api.POST("/admin/packs/{pack_id}/orders", { params: { path: { pack_id: packId } }, body: { method, return_url: returnUrl } })),
  );
}

/** Ask the payment provider whether an online order was paid. */
export function useRefreshOrder() {
  return useOrderMutation(async (orderId: string) => unwrap(await api.POST("/admin/pack-orders/{order_id}/refresh", { params: { path: { order_id: orderId } } })));
}

export function useCancelOrder() {
  return useOrderMutation(async (orderId: string) => unwrap(await api.POST("/admin/pack-orders/{order_id}/cancel", { params: { path: { order_id: orderId } } })));
}

/** Every company's pack orders, for the people who run Reelearn. */
export function usePlatformOrders() {
  return useQuery({ queryKey: keys.platformPackOrders, queryFn: async () => asPage(unwrap(await api.GET("/platform/pack-orders"))) });
}

export function useMarkOrderPaid() {
  return useOrderMutation(async ({ orderId, note }: { orderId: string; note?: string }) =>
    unwrap(await api.POST("/platform/pack-orders/{order_id}/mark-paid", { params: { path: { order_id: orderId } }, body: note ? { note } : {} })),
  );
}

export function useCancelOrderAsOperator() {
  return useOrderMutation(async (orderId: string) => unwrap(await api.POST("/platform/pack-orders/{order_id}/cancel", { params: { path: { order_id: orderId } } })));
}
