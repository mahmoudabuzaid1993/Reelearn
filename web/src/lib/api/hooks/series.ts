"use client";

import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "../client";
import { asPage, unwrap } from "../errors";
import { keys } from "@/lib/query/keys";
import type { Paths, Series } from "../types";

type SeriesCreate = Paths["/admin/series"]["post"]["requestBody"]["content"]["application/json"];
type SeriesPatch = Paths["/admin/series/{series_id}"]["patch"]["requestBody"]["content"]["application/json"];

/** Ordered sets of reels, such as "First week in the store". */
export function useSeriesList() {
  return useQuery({ queryKey: keys.series, queryFn: async () => asPage(unwrap(await api.GET("/admin/series"))) });
}

export function useSeries(id: string) {
  return useQuery({
    queryKey: keys.seriesOne(id),
    queryFn: async () => unwrap(await api.GET("/admin/series/{series_id}", { params: { path: { series_id: id } } })),
    enabled: Boolean(id),
  });
}

function useSeriesMutation<TVars>(fn: (vars: TVars) => Promise<Series>) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: fn,
    onSuccess: (series) => {
      qc.setQueryData(keys.seriesOne(series.id), series);
      void qc.invalidateQueries({ queryKey: keys.series, exact: true });
    },
  });
}

export function useCreateSeries() {
  return useSeriesMutation(async (body: SeriesCreate) => unwrap(await api.POST("/admin/series", { body })));
}

export function useUpdateSeries() {
  return useSeriesMutation(async ({ id, body }: { id: string; body: SeriesPatch }) =>
    unwrap(await api.PATCH("/admin/series/{series_id}", { params: { path: { series_id: id } }, body })),
  );
}

export function useSetSeriesReels() {
  return useSeriesMutation(async ({ id, reelIds }: { id: string; reelIds: string[] }) =>
    unwrap(await api.PUT("/admin/series/{series_id}/reels", { params: { path: { series_id: id } }, body: { reel_ids: reelIds } })),
  );
}

export function useDeleteSeries() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: async (id: string) => unwrap(await api.DELETE("/admin/series/{series_id}", { params: { path: { series_id: id } } })),
    onSuccess: (_data, id) => {
      qc.removeQueries({ queryKey: keys.seriesOne(id) });
      void qc.invalidateQueries({ queryKey: keys.series, exact: true });
    },
  });
}
