"use client";

import { useMutation, useQuery } from "@tanstack/react-query";
import { api } from "../client";
import { unwrap } from "../errors";
import { tokenStore } from "@/lib/auth/token-store";
import { persistSession } from "@/lib/auth/refresh";

export function useRequestOtp() {
  return useMutation({
    mutationFn: async (body: { tenant_slug: string; email?: string; phone?: string }) =>
      unwrap(await api.POST("/auth/otp/request", { body })),
  });
}

function deviceId(): string {
  if (typeof window === "undefined") return "server";
  const key = "reelearn.device";
  let id = window.localStorage.getItem(key);
  if (!id) {
    id = crypto.randomUUID();
    window.localStorage.setItem(key, id);
  }
  return id;
}

export function useVerifyOtp() {
  return useMutation({
    mutationFn: async (body: { challenge_id: string; code: string }) => {
      const pair = unwrap(
        await api.POST("/auth/otp/verify", {
          body: { ...body, device: { device_id: deviceId(), platform: "web", app_version: "web-0.1" } },
        }),
      );
      tokenStore.set(pair);
      await persistSession(pair.refresh_token);
      return pair;
    },
  });
}

/** The company behind a workspace code: its name, and whether its people may sign in with Microsoft. */
export function useTenantLookup(slug: string) {
  const code = slug.trim().toLowerCase();
  return useQuery({
    queryKey: ["tenant-lookup", code],
    enabled: /^[a-z0-9][a-z0-9-]{1,62}$/.test(code),
    retry: false,
    staleTime: 60_000,
    queryFn: async () => unwrap(await api.POST("/auth/tenant/lookup", { body: { slug: code } })),
  });
}

/** Begin sign-in with Microsoft: the answer is the address to send the browser to. */
export function useStartSso() {
  return useMutation({
    mutationFn: async (body: { tenant_slug: string; return_to: string; email?: string }) => unwrap(await api.POST("/auth/sso/start", { body })),
  });
}

/** Turn the one-time ticket from a Microsoft sign-in into a session, stored as a one-time-code sign-in is. */
export function useExchangeSso() {
  return useMutation({
    mutationFn: async (ticket: string) => {
      const pair = unwrap(
        await api.POST("/auth/sso/exchange", { body: { ticket, device: { device_id: deviceId(), platform: "web", app_version: "web-0.1" } } }),
      );
      tokenStore.set(pair);
      await persistSession(pair.refresh_token);
      return pair;
    },
  });
}
