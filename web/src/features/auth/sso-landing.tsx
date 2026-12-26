"use client";

import { useTranslations } from "next-intl";
import Link from "next/link";
import { useRouter, useSearchParams } from "next/navigation";
import { useEffect, useRef } from "react";
import { useExchangeSso } from "@/lib/api/hooks/auth";
import { isApiError } from "@/lib/api/errors";
import { Card, CardBody } from "@/components/ui/card";
import { ErrorNotice } from "@/components/ui/error-notice";
import { DEFAULT_AFTER_SIGNIN } from "@/lib/auth/config";

export function SsoLanding() {
  const t = useTranslations("auth");
  const router = useRouter();
  const params = useSearchParams();
  const ticket = params.get("sso_ticket");
  const reason = params.get("sso_error");
  const exchange = useExchangeSso();
  // A ticket works once, so it is spent once even when the page renders twice.
  const spent = useRef(false);

  useEffect(() => {
    if (!ticket || spent.current) return;
    spent.current = true;
    exchange.mutate(ticket, { onSuccess: () => router.replace(DEFAULT_AFTER_SIGNIN) });
  }, [ticket, exchange, router]);

  const failed = Boolean(reason) || exchange.isError || !ticket;
  return (
    <Card>
      <CardBody className="flex flex-col gap-4 py-6">
        <h1 className="font-display text-xl font-semibold text-ink">{failed ? t("ssoFailedTitle") : t("ssoTitle")}</h1>
        {reason ? (
          <p role="alert" className="text-sm text-ink" dir="auto">
            {reason}
          </p>
        ) : exchange.error && isApiError(exchange.error) && (exchange.error.status === 400 || exchange.error.status === 401) ? (
          // A ticket works once and for a short time; "your session has ended" would be the wrong thing to say.
          <p role="alert" className="text-sm text-ink">
            {t("ssoExpired")}
          </p>
        ) : exchange.error ? (
          <ErrorNotice error={exchange.error} />
        ) : !ticket ? (
          <p className="text-sm text-slate">{t("ssoMissing")}</p>
        ) : (
          <p role="status" className="text-sm text-slate">
            {t("ssoWorking")}
          </p>
        )}
        {failed ? (
          <Link href="/signin" className="text-sm font-medium text-ink underline underline-offset-2">
            {t("ssoBack")}
          </Link>
        ) : null}
      </CardBody>
    </Card>
  );
}
