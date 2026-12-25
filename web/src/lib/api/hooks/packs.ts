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
