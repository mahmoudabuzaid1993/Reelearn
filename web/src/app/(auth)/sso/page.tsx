import type { Metadata } from "next";
import { Suspense } from "react";
import { SsoLanding } from "@/features/auth/sso-landing";

export const metadata: Metadata = { title: "Sign in" };

/** Where Microsoft sign-in ends: the API sends the browser back here with a one-time ticket or a reason. */
export default function SsoPage() {
  return (
    <Suspense>
      <SsoLanding />
    </Suspense>
  );
}
