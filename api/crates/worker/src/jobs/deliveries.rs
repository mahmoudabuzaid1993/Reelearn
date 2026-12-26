//! `send_delivery`: everything that leaves the platform towards a person.
//!
//! Payload shapes (all enqueued by the API or the scheduler):
//! - `{ delivery_id, kind: "daily_minute" | "nudge" | "reminder" }`   a scheduled `deliveries` row
//! - `{ delivery_id, kind: "whatsapp_message", to, body, video_key }` a bot reply
//! - `{ kind: "invite", user_id }`                                     first invite after import
//! - `{ kind: "review_request", user_id, reel_id }`                    SME sign-off request
//! - `{ kind: "otp", channel, to, code }`                              one-time code
//!
//! WhatsApp goes through the `WhatsAppSender` provider; messages the business starts (codes,
//! invites, reminders, review requests) go out as the approved template for their purpose when
//! one is set. E-mail goes through the `EmailSender` provider (SMTP). Deliveries for the app go
//! out as push notifications through the `PushSender` provider to every device the person
//! registered; with no push key, or no registered device, they are recorded and the app shows
//! them when it opens.

use crate::jobs::{JobError, JobOutcome};
use crate::providers::{Notice, ProviderError, PushMessage, PushOutcome};
use crate::Ctx;
use chrono::Utc;
use reelearn_api::cache::keys;
use reelearn_db::repos::{deliveries, plans, reels, tenants, users};
use reelearn_domain::{Channel, DeliveryStatus};
use uuid::Uuid;

fn s(payload: &serde_json::Value, key: &str) -> Option<String> {
    payload
        .get(key)
        .and_then(|v| v.as_str())
        .map(|v| v.to_string())
}

fn uuid(payload: &serde_json::Value, key: &str) -> Option<Uuid> {
    s(payload, key).and_then(|v| v.parse().ok())
}

pub async fn send_delivery(
    ctx: &Ctx,
    tenant_id: Uuid,
    payload: &serde_json::Value,
) -> Result<JobOutcome, JobError> {
    let kind = s(payload, "kind").unwrap_or_default();
    match kind.as_str() {
        "otp" => send_otp(ctx, payload).await,
        "invite" => send_invite(ctx, tenant_id, payload).await,
        "review_request" => send_review_request(ctx, tenant_id, payload).await,
        "whatsapp_message" | "daily_minute" | "nudge" | "reminder" | "bot_reply" => {
            send_scheduled(ctx, tenant_id, payload, &kind).await
        }
        other => Err(JobError::Permanent(format!(
            "unknown delivery kind {other}"
        ))),
    }
}

async fn send_otp(ctx: &Ctx, payload: &serde_json::Value) -> Result<JobOutcome, JobError> {
    let to = s(payload, "to").ok_or_else(|| JobError::Permanent("otp without recipient".into()))?;
    let code = s(payload, "code").ok_or_else(|| JobError::Permanent("otp without code".into()))?;
    let channel = s(payload, "channel").unwrap_or_else(|| "whatsapp".into());
    let minutes = (ctx.state.config.otp_ttl_seconds / 60).max(1);
    if channel == "whatsapp" {
        let notice = Notice {
            purpose: "otp",
            language: s(payload, "language").unwrap_or_else(|| "ar".into()),
            params: vec![code.clone()],
            variant: 0,
        };
        let body = format!("Your Reelearn code is {code}. It expires in {minutes} minutes. · رمز دخولك إلى ريليرن هو {code}");
        let id = ctx
            .providers
            .whatsapp
            .send_notice(&to, &notice, &body)
            .await
            .map_err(provider_err)?;
        return Ok(JobOutcome::done(format!("otp via whatsapp → {id}")));
    }
    let body = format!(
        "Your Reelearn sign-in code is {code}\n\nIt expires in {minutes} minutes. If you did not ask for it, ignore this message.\n\nرمز دخولك إلى ريليرن هو {code}، وينتهي خلال {minutes} دقائق."
    );
    let answer = ctx
        .providers
        .email
        .send(&to, &format!("{code} is your Reelearn code"), &body)
        .await
        .map_err(provider_err)?;
    Ok(JobOutcome::done(format!("otp via email → {answer}")))
}

async fn send_invite(
    ctx: &Ctx,
    tenant_id: Uuid,
    payload: &serde_json::Value,
) -> Result<JobOutcome, JobError> {
    let user_id = uuid(payload, "user_id")
        .ok_or_else(|| JobError::Permanent("invite without user_id".into()))?;
    let mut tx = ctx.state.db.tenant_tx(tenant_id).await?;
    let tenant = tenants::get(tx.conn(), tenant_id).await?;
    let user = users::get(tx.conn(), user_id).await?;
    let link = format!(
        "{}/t/{}?inv=welcome",
        ctx.state.config.public_base_url.trim_end_matches('/'),
        tenant.slug
    );
    let Some(phone) = user.phone_e164.clone() else {
        let Some(email) = user.email.clone() else {
            tx.commit().await?;
            return Ok(JobOutcome::done(
                "invite skipped: no phone or e-mail".into(),
            ));
        };
        let delivery = deliveries::schedule(
            tx.conn(),
            tenant_id,
            user.id,
            None,
            Channel::App,
            "invite",
            Utc::now(),
        )
        .await?;
        tx.commit().await?;
        let body = format!(
            "Hi {},\n\n{} added you to Reelearn: one minute a day on your job.\n\nOpen it here: {link}\n",
            user.first_name(),
            tenant.name
        );
        let subject = format!("{} invited you to Reelearn", tenant.name);
        return deliver_email(ctx, tenant_id, delivery.id, &email, &subject, &body).await;
    };
    let body = match user.preferred_language.as_str() {
        "ar" => format!("أهلاً {} 👋 {} أضافتك إلى ريليرن: دقيقة كل يوم عن عملك، على هذا الرقم، في وقت الدوام. أرسلي ابدأ لتصلك أول ريل، أو افتحي التطبيق: {link}", user.first_name(), tenant.name),
        _ => format!("Hi {} 👋 {} added you to Reelearn: one minute a day on your job, on this number, during your shift. Reply START for today's first reel, or open the app: {link}", user.first_name(), tenant.name),
    };
    let delivery = deliveries::schedule(
        tx.conn(),
        tenant_id,
        user.id,
        None,
        Channel::Whatsapp,
        "invite",
        Utc::now(),
    )
    .await?;
    tx.commit().await?;
    let notice = Notice {
        purpose: "invite",
        language: user.preferred_language.clone(),
        params: vec![user.first_name().to_string(), tenant.name.clone(), link],
        variant: 0,
    };
    deliver_whatsapp(
        ctx,
        tenant_id,
        delivery.id,
        &phone,
        &body,
        None,
        Some(notice),
    )
    .await
}

async fn send_review_request(
    ctx: &Ctx,
    tenant_id: Uuid,
    payload: &serde_json::Value,
) -> Result<JobOutcome, JobError> {
    let user_id = uuid(payload, "user_id")
        .ok_or_else(|| JobError::Permanent("review request without user_id".into()))?;
    let reel_id = uuid(payload, "reel_id")
        .ok_or_else(|| JobError::Permanent("review request without reel_id".into()))?;
    let mut tx = ctx.state.db.tenant_tx(tenant_id).await?;
    let user = users::get(tx.conn(), user_id).await?;
    let reel = reels::get(tx.conn(), reel_id).await?;
    let link = format!(
        "{}/studio/reels/{}/publish",
        ctx.state.config.public_base_url.trim_end_matches('/'),
        reel.id
    );
    let body = format!(
        "Hi {}, a reel is waiting for your sign-off: “{}”. Review it here: {link}",
        user.first_name(),
        reel.title
    );
    let channel = if user.phone_e164.is_some() {
        Channel::Whatsapp
    } else {
        Channel::App
    };
    let first_name = user.first_name().to_string();
    let delivery = deliveries::schedule(
        tx.conn(),
        tenant_id,
        user.id,
        None,
        channel,
        "review_request",
        Utc::now(),
    )
    .await?;
    tx.commit().await?;
    match (user.phone_e164, user.email) {
        (Some(phone), _) => {
            let notice = Notice {
                purpose: "review",
                language: user.preferred_language.clone(),
                params: vec![first_name, reel.title.clone(), link],
                variant: 0,
            };
            deliver_whatsapp(
                ctx,
                tenant_id,
                delivery.id,
                &phone,
                &body,
                None,
                Some(notice),
            )
            .await
        }
        (None, Some(email)) => {
            let subject = format!("A reel is waiting for your sign-off: {}", reel.title);
            deliver_email(ctx, tenant_id, delivery.id, &email, &subject, &body).await
        }
        (None, None) => {
            let message = PushMessage {
                title: "A reel is waiting for your sign-off".into(),
                body: reel.title.clone(),
                kind: "review_request".into(),
                route: "/".into(),
            };
            match push_to_user(ctx, tenant_id, user_id, &message).await {
                Ok(devices) if devices > 0 => {
                    mark_pushed(ctx, tenant_id, delivery.id, devices).await
                }
                _ => mark_logged(ctx, tenant_id, delivery.id, "app").await,
            }
        }
    }
}

/// The notification for a scheduled delivery. `fallback` is the message written for chat, used
/// as it is for reminders, whose wording rotates.
fn push_copy(kind: &str, language: &str, name: &str, reels: usize, fallback: &str) -> PushMessage {
    let (title, body) = match (kind, language) {
        ("daily_minute", "ar") => (
            "دقيقتك اليوم جاهزة".to_string(),
            match reels {
                0 => format!("{name}، حوالي دقيقة واحدة."),
                n => format!("{name}، {n} ريل وسؤال لكل منها، حوالي دقيقة."),
            },
        ),
        ("daily_minute", "ur") => (
            "آج کی منٹ تیار ہے".to_string(),
            match reels {
                0 => format!("{name}، تقریباً ایک منٹ۔"),
                n => format!("{name}، {n} ریلز، ہر ایک کے بعد ایک سوال، تقریباً ایک منٹ۔"),
            },
        ),
        ("daily_minute", _) => (
            "Today's minute is ready".to_string(),
            match reels {
                0 => format!("{name}, it takes about a minute."),
                1 => format!("{name}, one reel and one question, about a minute."),
                n => format!("{name}, {n} reels, one question each, about a minute."),
            },
        ),
        ("nudge", "ar") => (
            "دقيقتك اليوم بانتظارك".to_string(),
            format!("{name}، ريلات قصيرة وسؤال واحد لكل منها."),
        ),
        ("nudge", _) => (
            "Today's minute is still waiting".to_string(),
            format!("{name}, a few short reels, one question each."),
        ),
        _ => ("Reelearn".to_string(), fallback.to_string()),
    };
    PushMessage {
        title,
        body,
        kind: kind.to_string(),
        route: "/play".into(),
    }
}

/// Sends to every device the person registered and forgets the ones the push service says are
/// gone. Returns how many devices took it; an error only when none did and something failed.
async fn push_to_user(
    ctx: &Ctx,
    tenant_id: Uuid,
    user_id: Uuid,
    message: &PushMessage,
) -> Result<usize, ProviderError> {
    let push = &ctx.providers.push;
    if !push.configured() {
        return Ok(0);
    }
    let db = |e: reelearn_db::DbError| ProviderError::Unavailable(e.to_string());
    let mut tx = ctx.state.db.tenant_tx(tenant_id).await.map_err(db)?;
    let tokens = users::push_tokens(tx.conn(), user_id).await.map_err(db)?;
    tx.commit().await.map_err(db)?;
    let mut sent = 0;
    let mut gone = Vec::new();
    let mut failure = None;
    for token in &tokens {
        match push.send(token, message).await {
            Ok(PushOutcome::Sent(_)) => sent += 1,
            Ok(PushOutcome::Unregistered) => gone.push(token.as_str()),
            Err(e) => failure = Some(e),
        }
    }
    if !gone.is_empty() {
        let mut tx = ctx.state.db.tenant_tx(tenant_id).await.map_err(db)?;
        for token in gone {
            users::forget_push_token(tx.conn(), token)
                .await
                .map_err(db)?;
        }
        tx.commit().await.map_err(db)?;
    }
    match (sent, failure) {
        (0, Some(e)) => Err(e),
        _ => Ok(sent),
    }
}

async fn mark_pushed(
    ctx: &Ctx,
    tenant_id: Uuid,
    delivery_id: Uuid,
    devices: usize,
) -> Result<JobOutcome, JobError> {
    let mut tx = ctx.state.db.tenant_tx(tenant_id).await?;
    deliveries::mark(
        tx.conn(),
        delivery_id,
        DeliveryStatus::Sent,
        Some("push"),
        None,
    )
    .await?;
    tx.commit().await?;
    Ok(JobOutcome::done(format!("push → {devices} device(s)")))
}

async fn send_scheduled(
    ctx: &Ctx,
    tenant_id: Uuid,
    payload: &serde_json::Value,
    kind: &str,
) -> Result<JobOutcome, JobError> {
    let delivery_id = uuid(payload, "delivery_id")
        .ok_or_else(|| JobError::Permanent(format!("{kind} without delivery_id")))?;
    let mut tx = ctx.state.db.tenant_tx(tenant_id).await?;
    let Some(delivery) = deliveries::get(tx.conn(), delivery_id).await? else {
        tx.commit().await?;
        return Ok(JobOutcome::done(
            "delivery row gone; nothing to send".into(),
        ));
    };
    if delivery.status != DeliveryStatus::Scheduled {
        tx.commit().await?;
        return Ok(JobOutcome::done(format!(
            "delivery already {}",
            delivery.status.as_str()
        )));
    }
    let user = users::get(tx.conn(), delivery.user_id).await?;
    let mut variant = 0;
    let (body, video_key) = match kind {
        "whatsapp_message" | "bot_reply" => (s(payload, "body").unwrap_or_default(), s(payload, "video_key")),
        "nudge" => (
            match user.preferred_language.as_str() {
                "ar" => format!("{}، دقيقتك اليوم لم تبدأ بعد. ثلاث ريلات قصيرة وسؤال واحد لكل منها. أرسل ابدأ.", user.first_name()),
                _ => format!("{}, today's minute is still waiting: three short reels, one question each. Reply START.", user.first_name()),
            },
            None,
        ),
        "reminder" => {
            // Each person gets the wording they saw longest ago.
            let (recent, sent) = deliveries::reminder_history(tx.conn(), user.id).await?;
            variant = usize::try_from(sent).unwrap_or(0);
            let away = user
                .last_seen_at
                .map(|at| (Utc::now() - at).num_days())
                .unwrap_or(0);
            let wording = reelearn_domain::reminders::pick(
                &recent,
                &user.preferred_language,
                &user.first_name(),
                away,
                user.id.as_u128(),
            );
            // With approved WhatsApp templates the words are the template's, not ours.
            let ours = !(delivery.channel.includes_whatsapp()
                && user.phone_e164.is_some()
                && ctx.providers.whatsapp.has_template("reminder"));
            if ours {
                deliveries::set_template(tx.conn(), delivery.id, wording.id).await?;
            }
            (wording.text, None)
        }
        _ => daily_minute_message(&mut tx, &user, delivery.plan_id).await?,
    };
    // What the notification says: the same thought as the message, without "reply START".
    let push = match kind {
        "whatsapp_message" | "bot_reply" => None,
        _ if !delivery.channel.includes_app() => None,
        "daily_minute" => {
            let reels = match delivery.plan_id {
                Some(plan_id) => plans::items(tx.conn(), plan_id)
                    .await?
                    .iter()
                    .filter(|i| i.reel_id.is_some())
                    .count(),
                None => 0,
            };
            Some(push_copy(
                kind,
                &user.preferred_language,
                &user.first_name(),
                reels,
                &body,
            ))
        }
        _ => Some(push_copy(
            kind,
            &user.preferred_language,
            &user.first_name(),
            0,
            &body,
        )),
    };
    tx.commit().await?;
    let whatsapp_too = user.phone_e164.is_some() && delivery.channel.includes_whatsapp();
    if let Some(message) = push {
        match push_to_user(ctx, tenant_id, user.id, &message).await {
            Ok(0) => {}
            Ok(devices) if !whatsapp_too => {
                return mark_pushed(ctx, tenant_id, delivery.id, devices).await;
            }
            Ok(_) => {}
            // With WhatsApp also on its way, a push problem does not hold the message back.
            Err(e) if whatsapp_too => {
                tracing::warn!(delivery_id = %delivery.id, error = %e, "push failed; sending by WhatsApp only");
            }
            Err(e) if e.is_transient() => return Err(JobError::Transient(e.to_string())),
            Err(e) => {
                let mut tx = ctx.state.db.tenant_tx(tenant_id).await?;
                deliveries::mark(
                    tx.conn(),
                    delivery.id,
                    DeliveryStatus::Failed,
                    None,
                    Some(&e.to_string()),
                )
                .await?;
                tx.commit().await?;
                return Err(JobError::Permanent(e.to_string()));
            }
        }
    }
    if delivery.channel == Channel::Teams && !matches!(kind, "whatsapp_message" | "bot_reply") {
        // The same words a phone notification carries: Teams shows a title and one line.
        let copy = push_copy(kind, &user.preferred_language, &user.first_name(), 0, &body);
        return deliver_teams(ctx, tenant_id, delivery.id, user.email.as_deref(), &copy).await;
    }
    // Bot replies answer a message the person just sent, so they go as they are. Everything the
    // platform starts by itself is a notice.
    let notice = match kind {
        "whatsapp_message" | "bot_reply" => None,
        _ => Some(Notice {
            purpose: "reminder",
            language: user.preferred_language.clone(),
            params: vec![user.first_name().to_string()],
            variant,
        }),
    };
    match (
        user.phone_e164.clone(),
        delivery.channel.includes_whatsapp(),
    ) {
        (Some(phone), true) => {
            deliver_whatsapp(
                ctx,
                tenant_id,
                delivery.id,
                &phone,
                &body,
                video_key.as_deref(),
                notice,
            )
            .await
        }
        _ => mark_logged(ctx, tenant_id, delivery.id, delivery.channel.as_str()).await,
    }
}

async fn daily_minute_message(
    tx: &mut reelearn_db::TenantTx,
    user: &users::UserRow,
    plan_id: Option<Uuid>,
) -> Result<(String, Option<String>), JobError> {
    let Some(plan_id) = plan_id else {
        return Ok((
            format!(
                "{}, your minute for today is ready. Reply START.",
                user.first_name()
            ),
            None,
        ));
    };
    let items = plans::items(tx.conn(), plan_id).await?;
    let reel_count = items.iter().filter(|i| i.reel_id.is_some()).count();
    let first_video = match items.iter().find_map(|i| i.reel_id) {
        Some(rid) => reels::find(tx.conn(), rid).await?.and_then(|r| r.video_key),
        None => None,
    };
    let body = match user.preferred_language.as_str() {
        "ar" => format!("صباح الخير {}. دقيقتك اليوم: {} ريل وسؤال واحد لكل منها، حوالي دقيقة. أرسل ابدأ.", user.first_name(), reel_count),
        "ur" => format!("صبح بخیر {}۔ آج کی آپ کی منٹ: {} ریلز، ہر ایک کے بعد ایک سوال، تقریباً ایک منٹ۔ ابدأ لکھیں۔", user.first_name(), reel_count),
        _ => format!("Good morning {}. Today's minute: {} reels, one question each, about a minute. Reply START.", user.first_name(), reel_count),
    };
    Ok((body, first_video))
}

async fn deliver_whatsapp(
    ctx: &Ctx,
    tenant_id: Uuid,
    delivery_id: Uuid,
    phone: &str,
    body: &str,
    video_key: Option<&str>,
    notice: Option<Notice>,
) -> Result<JobOutcome, JobError> {
    let whatsapp = &ctx.providers.whatsapp;
    let result = match (&notice, video_key) {
        // A template carries the message; the reel itself follows when the person replies.
        (Some(n), _) if whatsapp.has_template(n.purpose) => {
            whatsapp.send_notice(phone, n, body).await
        }
        (Some(n), None) => whatsapp.send_notice(phone, n, body).await,
        (_, Some(key)) => {
            let url = reelearn_api::services::storage::presign_get(&ctx.state, key).await;
            ctx.state
                .cache
                .set_string(
                    &keys::media(key),
                    &url,
                    std::time::Duration::from_secs(50 * 60),
                )
                .await;
            whatsapp.send_video(phone, body, &url).await
        }
        (None, None) => whatsapp.send_text(phone, body).await,
    };
    let mut tx = ctx.state.db.tenant_tx(tenant_id).await?;
    match result {
        Ok(provider_ref) => {
            deliveries::mark(
                tx.conn(),
                delivery_id,
                DeliveryStatus::Sent,
                Some(&provider_ref),
                None,
            )
            .await?;
            deliveries::log_whatsapp(
                tx.conn(),
                tenant_id,
                None,
                phone,
                "out",
                Some(body),
                None,
                Some(&provider_ref),
            )
            .await?;
            tx.commit().await?;
            Ok(JobOutcome::done(format!("whatsapp → {provider_ref}")))
        }
        Err(e) if e.is_transient() => {
            tx.rollback().await?;
            Err(JobError::Transient(e.to_string()))
        }
        Err(e) => {
            deliveries::mark(
                tx.conn(),
                delivery_id,
                DeliveryStatus::Failed,
                None,
                Some(&e.to_string()),
            )
            .await?;
            tx.commit().await?;
            Err(JobError::Permanent(e.to_string()))
        }
    }
}

async fn deliver_email(
    ctx: &Ctx,
    tenant_id: Uuid,
    delivery_id: Uuid,
    to: &str,
    subject: &str,
    body: &str,
) -> Result<JobOutcome, JobError> {
    let result = ctx.providers.email.send(to, subject, body).await;
    let mut tx = ctx.state.db.tenant_tx(tenant_id).await?;
    match result {
        Ok(answer) => {
            deliveries::mark(
                tx.conn(),
                delivery_id,
                DeliveryStatus::Sent,
                Some("email"),
                None,
            )
            .await?;
            tx.commit().await?;
            Ok(JobOutcome::done(format!("email → {answer}")))
        }
        Err(e) if e.is_transient() => {
            tx.rollback().await?;
            Err(JobError::Transient(e.to_string()))
        }
        Err(e) => {
            deliveries::mark(
                tx.conn(),
                delivery_id,
                DeliveryStatus::Failed,
                None,
                Some(&e.to_string()),
            )
            .await?;
            tx.commit().await?;
            Err(JobError::Permanent(e.to_string()))
        }
    }
}

/// A line in the person's Teams Activity feed, through the company's own Microsoft app
/// registration. Without the Teams integration the delivery is recorded, as before.
async fn deliver_teams(
    ctx: &Ctx,
    tenant_id: Uuid,
    delivery_id: Uuid,
    email: Option<&str>,
    copy: &PushMessage,
) -> Result<JobOutcome, JobError> {
    use reelearn_api::services::microsoft::{Graph, MicrosoftError, TeamsNotice};
    let mut tx = ctx.state.db.tenant_tx(tenant_id).await?;
    let row =
        reelearn_db::repos::integrations::find(tx.conn(), reelearn_domain::IntegrationKind::Teams)
            .await?;
    tx.commit().await?;
    let config = row
        .filter(|r| r.status == "connected")
        .and_then(|r| r.config_enc)
        .and_then(|b| ctx.state.secrets.decrypt_json(&b).ok())
        .and_then(|v| v.as_object().cloned());
    let Some(config) = config else {
        return mark_logged(ctx, tenant_id, delivery_id, "teams").await;
    };
    let fail = |message: String| async move {
        let mut tx = ctx.state.db.tenant_tx(tenant_id).await?;
        deliveries::mark(
            tx.conn(),
            delivery_id,
            DeliveryStatus::Failed,
            None,
            Some(&message),
        )
        .await?;
        tx.commit().await?;
        Err::<JobOutcome, JobError>(JobError::Permanent(message))
    };
    let Some(email) = email.filter(|e| !e.trim().is_empty()) else {
        return fail("this person has no work e-mail, which is how Teams finds them".into()).await;
    };
    let graph = match Graph::from_config(ctx.state.http.clone(), &config) {
        Ok(g) => g,
        Err(e) => return fail(e.to_string()).await,
    };
    let notice = TeamsNotice {
        title: copy.title.clone(),
        body: copy.body.clone(),
    };
    match graph.notify(email, &notice).await {
        Ok(reference) => {
            let mut tx = ctx.state.db.tenant_tx(tenant_id).await?;
            deliveries::mark(
                tx.conn(),
                delivery_id,
                DeliveryStatus::Sent,
                Some(&reference),
                None,
            )
            .await?;
            tx.commit().await?;
            Ok(JobOutcome::done("teams notification sent".into()))
        }
        Err(MicrosoftError::Temporary(m)) => Err(JobError::Transient(m)),
        Err(e) => fail(e.to_string()).await,
    }
}

async fn mark_logged(
    ctx: &Ctx,
    tenant_id: Uuid,
    delivery_id: Uuid,
    channel: &str,
) -> Result<JobOutcome, JobError> {
    let mut tx = ctx.state.db.tenant_tx(tenant_id).await?;
    deliveries::mark(
        tx.conn(),
        delivery_id,
        DeliveryStatus::Sent,
        Some("logged"),
        None,
    )
    .await?;
    tx.commit().await?;
    tracing::info!(%delivery_id, channel, "delivery recorded for the app; no push was sent");
    Ok(JobOutcome::done(format!(
        "{channel} delivery recorded (no provider)"
    )))
}

fn provider_err(e: ProviderError) -> JobError {
    if e.is_transient() {
        JobError::Transient(e.to_string())
    } else {
        JobError::Permanent(e.to_string())
    }
}
