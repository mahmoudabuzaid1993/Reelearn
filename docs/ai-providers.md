# AI providers

Every AI and messaging provider Reelearn uses is configured from the console, per company, with a
platform layer above it for commercials. Code: `api/crates/domain/src/ai.rs` (rules, no I/O),
`api/crates/api/src/services/ai.rs` (resolution), `api/crates/api/src/routes/platform.rs`,
`api/crates/worker/src/providers/` (adapters), migration `db/migrations/0005_ai_providers.sql`.

## Who does what

| Provider | Kind | Does |
|---|---|---|
| Meta Muse | `ai_muse` | Writes scripts, questions, translations and podcast moments; transcribes; makes 9:16 keyframes (ffmpeg turns them into video) |
| Claude | `ai_claude` | Writes the same things as Muse; the company picks which one writes |
| TypeSafe Jev | `ai_typesafe` | **Judges, never writes.** Checks each draft, checks and connects tags, matches reels to job titles |
| Higgsfield | `ai_higgsfield` | Video clips, fitted to the reel length with the narration over them (Muse keyframes when this is not set) |
| ElevenLabs | `voice` | Narration (reels are captioned only when this is not set) |
| OpenAI-compatible transcription | `asr` | Transcripts (Muse transcribes when this is not set) |
| WhatsApp Business | `whatsapp` | Sign-in codes, invites, the daily minute, reminders, bot replies |
| E-mail (SMTP) | `email` | Sign-in codes by e-mail, review requests, invites for people without a number |
| Firebase Cloud Messaging | `push` | Notifications on the phone: the daily minute, reminders, a manager's nudge, review requests. **One key for the whole platform**, never a company's |

The company admin chooses the writer (automatic: Muse when it has a key, else Claude) and switches
the Jev features under **Settings → AI**.

## Every key, where it is set and what it does

Each key can be set in three places. A company's own value (Settings → Integrations) wins, then
the platform operator's (Platform → Platform keys), then the server environment. Secrets are
encrypted at rest and never shown again. **Test** calls the vendor with the saved key.

| Integration | Vendor and API | Settings | Without it |
|---|---|---|---|
| Meta Muse (`ai_muse`) | Meta Model API | `api_key`, `model`, `base_url` | Claude writes, if it has a key |
| Claude (`ai_claude`) | Anthropic Messages API | `api_key`, `model` | Muse writes, if it has a key |
| TypeSafe Jev (`ai_typesafe`) | System One | `api_key`, `model`, `base_url` | drafts are not checked |
| Video (`ai_higgsfield`) | Higgsfield request API: submit, poll `status_url`, download | `api_key` (key ID), `secret` (key secret), `model` (endpoint path, default `kling-video/v3.0/pro/text-to-video`) | Muse Image keyframes |
| Voice (`voice`) | ElevenLabs text to speech | `api_key`, `default_voice` (voice ID), `model` | reels have captions, no narration |
| Transcription (`asr`) | OpenAI audio transcriptions, or any service with the same API | `api_key`, `model`, `base_url` | Muse Voice Transcribe |
| WhatsApp (`whatsapp`) | WhatsApp Business Cloud API | `phone_number_id`, `access_token`, `app_secret`, `verify_token`, `template_otp`, `template_invite`, `template_reminder`, `template_review`, `template_language` | phone sign-in and WhatsApp delivery are refused with the reason |
| E-mail (`email`) | SMTP | `host`, `port`, `security`, `username`, `password`, `from`, `from_name` | e-mail sign-in is refused with the reason |
| Push (`push`) | Firebase Cloud Messaging HTTP v1 | `project_id`, `client_email`, `private_key` (Platform page or `FCM_*` in the environment only) | app deliveries are recorded and shown when the app opens |

In production nothing falls back to placeholder output. A step whose provider has no key fails
with a message naming the missing key, and a sign-in code request answers 503 when its channel
cannot deliver. Development and tests use the fakes.

**Narration voices.** The studio's voice pickers are filled from `GET /admin/voices`, which lists
the voices in the company's voice account (ElevenLabs `GET /v1/voices`). "Default voice" sends no
voice ID, so the provider's `default_voice` setting is used.

**WhatsApp templates.** WhatsApp delivers a message the business starts only as an approved
template, unless the person wrote in the last 24 hours. Create these in WhatsApp Manager and put
their names in the WhatsApp settings; a purpose with no template is sent as plain text:

| Setting | Template category | Body variables, in order |
|---|---|---|
| `template_otp` | Authentication, with a copy-code button | the code |
| `template_invite` | Utility | first name, company, link |
| `template_reminder` (a comma-separated list rotates) | Utility | first name |
| `template_review` | Utility | first name, reel title, link |

**Webhooks.** `POST /v1/webhooks/whatsapp` is accepted when its signature matches the platform's
`app_secret` or any company's own; the `verify_token` handshake works the same way. A company
that connects its own Meta app therefore needs no server change.

**Your own bridge.** Set `provider` to `custom` on video, voice or transcription, with `base_url`
and a `webhook_secret`, to put your own service in front of a vendor Reelearn has no adapter for.
The contract is at the top of `api/crates/worker/src/providers/real.rs`.

**Push notifications.** One Firebase project serves both phones (an iPhone gets its
notifications through the APNs key uploaded to that project). Its service account is a platform
key: set `project_id`, `client_email` and `private_key` under Platform → Platform keys, or as
`FCM_PROJECT_ID`, `FCM_CLIENT_EMAIL` and `FCM_PRIVATE_KEY`. A company cannot set it (422) and it
sits outside AI plans and budgets. **Test** signs in to Google and asks Firebase to validate a
message without sending one.

- The app registers its device with `PUT /me/push-token` once the person allows notifications,
  and again when Firebase rotates the token. Reminders off, a channel other than the app, or
  signing out removes it. A token belongs to one install: the last person to sign in on a shared
  phone gets the reminders.
- The worker pushes scheduled deliveries (`daily_minute`, `reminder`, `nudge`) whose channel
  includes the app, and review requests for people with no phone or e-mail. A person on "both"
  gets the WhatsApp message and the notification; a failed push never holds the WhatsApp one back.
- Delivery windows, quiet hours and the reminders-per-day limit are decided before a delivery is
  created, so push follows the same rules as WhatsApp.
- A token Firebase reports as gone is forgotten. With no key, or no registered device, the
  delivery is recorded as before.
- The message carries `kind` and `route`; tapping a reminder opens the reels.

Phone-side setup is in `mobile/README.md`.

### Company integrations beyond AI

Each of these is set by a company's admin under **Settings → Integrations** and has a **Test**
button that calls the vendor. All were built against mock servers that follow the vendors'
documentation; none has run against a real account yet.

| Integration | What it does | Settings | Vendor-side setup |
|---|---|---|---|
| Microsoft Entra sign-in (`sso_entra`) | People sign in with their Microsoft work account instead of a one-time code. OpenID Connect, authorization code with PKCE. The person is matched to the company's list by work e-mail; nobody is created by signing in. One-time codes keep working. | `tenant_id` (directory ID), `client_id`, `client_secret` | Register an app in Entra with the redirect URI `<PUBLIC_BASE_URL>/v1/auth/sso/callback` and the delegated scopes `openid profile email`. |
| Jisr (`hris_jisr`) | The employee list in Jisr becomes the people list: once a day and on **Sync now**. Rules are below. | `slug` (the first part of the company's Jisr address), `api_key`, `secret` | Jisr → Settings → API Keys: generate a key and tick the employee APIs for it. |
| Microsoft Teams (`teams`) | The daily minute, reminders and a manager's nudge arrive as a Teams activity notification for people whose delivery channel is Teams. | `tenant_id`, `client_id`, `client_secret`, `teams_app_id`, `entity_id` (optional, default `today`) | A Teams app must exist in the customer's Teams (template in `docs/teams-app/`), with `webApplicationInfo.id` set to the client ID. The Entra app needs the **application** permissions `TeamsActivity.Send`, `User.Read.All` and `TeamsAppInstallation.ReadWriteSelfForUser.All`, with admin consent. |
| Veo (`ai_veo`) | Motion-style reels are rendered by Veo 3.1 on Google Cloud (Vertex AI); other styles keep the company's main video provider. | `project_id`, `client_email`, `private_key` (a Google Cloud service account), `location` (default `us-central1`), `model` (default `veo-3.1-fast-generate-001`) | Enable Vertex AI in the project and give the service account the Vertex AI User role. Also settable for the whole platform (`VEO_*`). |
| Customer storage (`storage`) | The company's uploads, reels, captions and exports are written to its own S3-compatible bucket. Files made before the switch are still read from the platform's bucket. | `bucket`, `access_key`, `secret_key`, `region`, `endpoint`, `public_endpoint`, `addressing` (`virtual` for AWS-style host names) | A bucket and a key that may read, write and delete in it. **Test** writes, reads and deletes a small object. |
| Bayzat (`hris_bayzat`) | **Not built.** Bayzat publishes no API documentation; its specification is behind a partner login. The console shows it as "Coming soon" and the API refuses its keys (422). | | Ask Bayzat for partner API access; people can be added by CSV meanwhile. |

**Jisr sync rules.** A person is matched by Jisr ID, then employee number, then work e-mail,
then phone. HR owns the name, employee number, job title, location and line manager; a role,
language, delivery settings or group set in Reelearn is never overwritten. An e-mail or phone is
only filled in when empty. The department becomes a group and membership is only ever added.
Only people who came from Jisr are deactivated, only when Jisr lists them as inactive, and never
an admin. An employee with neither a work e-mail nor a usable phone is skipped and named in the
report. An empty answer from Jisr changes nothing. Every run is in the audit log
(`hris.sync`). Jisr's endpoint paths (`/openapi/v1/auth`, `/openapi/v1/employees`) and field
names come from its help centre and published third-party connectors, not from a tenant we
could log in to. Both addresses exist and refuse made-up credentials the way the code expects
(checked 26 December 2026), but the employee fields are unconfirmed: **check the first sync
against the first customer's Jisr account.**

**Microsoft sign-in on the phone.** The phone app offers the same sign-in: it opens the
system browser and returns to `reelearn://sso` with a one-use ticket. No extra redirect URI is
registered in Entra for it, because Microsoft always redirects to the server. Checked on an
iPhone simulator up to Microsoft's page; a full sign-in needs a real Entra directory.

**Teams limits.** Microsoft allows an app to send activity notifications only to people who
have the Teams app installed; the platform installs it for a person on the first refusal and
tries once more. Notifications on Teams mobile need the app allow-listed by Microsoft. A person
is found by work e-mail, so someone without one cannot be reached.

**Veo limits.** Google shut the Veo models down in the Gemini API during 2026; this uses
Vertex AI. Clips are 4, 6 or 8 seconds and are fitted to the reel length like any other clip.
The request shape was confirmed from Google's documentation; the fields `durationSeconds`,
`generateAudio` and the inline `bytesBase64Encoded` answer were not confirmed and need one real
render to prove.

### Payments (`payments`), platform only

Topic packs can carry a price (see `docs/formats.md`). The payment account is the platform's,
set on **Platform → Platform keys** or in the environment, never by a company.

| Setting | Meaning |
|---|---|
| `secret_key` (`MOYASAR_SECRET_KEY`) | Moyasar secret API key. `sk_test_…` takes no real money. Without it only bank transfer is offered. |
| `webhook_secret` (`MOYASAR_WEBHOOK_SECRET`) | Optional. The secret set on a Moyasar webhook for `payment_paid`; events with a different one are refused. |
| `vat_percent` (`PAYMENTS_VAT_PERCENT`) | VAT added to a pack's price. Default 15. |
| `bank_details` (`PAYMENTS_BANK_DETAILS`) | Shown to a company that orders by bank transfer. |

- Moyasar's hosted invoice page takes the card; the platform never sees one.
- An online order is paid only after the platform reads the invoice back from Moyasar and finds
  it paid in full in the right currency. A webhook (`POST /v1/webhooks/moyasar`), the invoice's
  callback and the buyer's return are only reasons to look.
- A live key works only from server addresses allowed in the Moyasar dashboard.
- An order is a payment request, not a tax invoice. A ZATCA-compliant tax invoice has to come
  from the seller's accounting system; nothing here issues one.

**Server-only secrets.** `DATABASE_URL`, `REDIS_URL`, `S3_*`, `JWT_*` and `SECRETS_KEY` stay in
the server environment: the API needs them before it can read anything from the database.

## Whose key is used

For each provider, for each company, on every job (`services::ai::resolve`):

1. **The company's own key** (Settings → Integrations, or "Add your key" on the AI tab). Always wins.
2. **The platform's key**, set by the platform operator under **Platform → Platform keys** (or, as a
   fallback, in the server environment), **if** the company's AI plan allows platform keys for that
   provider **and** this month's billed platform-key spend is under the plan's budget.
3. Otherwise the provider is unavailable. A writer kept off by the plan or the budget fails the step
   with the reason shown to the admin ("this month's AI budget on the platform's key is used up; add
   your own key or raise the plan") instead of producing placeholder content. Jev is advisory: when it
   is unavailable the draft is still made and carries a note.

Development (`PROVIDERS` unset or `fake`) runs every company on deterministic fakes, including a fake
judge, so the whole flow works offline.

## The AI plan (commercials)

Set per company by the platform operator (`PUT /platform/tenants/{id}/ai-plan`):

- `platform_keys`: may the company use Reelearn's keys at all ("bring your own keys" tier when off)
- `allowed`: which providers are included on Reelearn's keys (empty = all), e.g. include Jev but not Claude
- `monthly_budget_usd`: ceiling on billed platform-key spend per calendar month (null = unlimited)
- `markup_pct`: added to platform-key cost on the company's bill (0 to 500)

Every billable call lands in `ai_usage` (monthly partitions) with provider, capability (write,
judge, render, voice, transcribe), **key source** (company or platform), model, tokens, units and a
cost from the provider's prices. Prices are entered per provider by the platform operator (per
million input and output tokens, or per call); TypeSafe's published Jev price ($0.042 per million
input tokens, output free) is built in. An unpriced call is counted, never costed as zero.

The platform operator downloads the month's invoice lines as CSV (`GET /platform/usage.csv`):
one line per company × provider × capability × key source × model with cost, markup and billable
amount. Companies see their own usage under Settings → AI.

Platform operators are people in `platform_operators`, not a company role. Grant with:

```
reelearn-api grant-platform-operator someone@example.com
```

The check runs on every request, so removing the row revokes access at once. Platform tables are
revoked from the tenant-scoped database role.

## TypeSafe Jev

Jev (TypeSafe AI's first System One model) answers typed questions about a state in one parallel
pass and returns calibrated probabilities: Noul (probability a statement is true), Score (expected
level on a rubric) and Choice. It does not generate text and cannot return a malformed answer.
`POST https://api.typesafe.ai/v1/systemone`, bearer key, `model: jev-latest` by default.

Following TypeSafe's guidance, **Jev makes the judgements and code makes the decisions**. Every
question's wording lives in `providers/jev.rs`; every rule that turns answers into a decision lives
in `reelearn_domain::ai::review`, unit-tested.

### Draft quality check (after the question step)

State: the reel (title, topic, language, script), up to 12,000 characters of the source, the
question. Questions:

| Name | Type | Asks |
|---|---|---|
| `grounded` | noul | Every factual claim in the script is supported by the source |
| `on_topic` | noul | The script teaches something about the reel's topic |
| `unsafe_content` | noul | The script contains content unsuitable for training at work (hazard training excluded) |
| `caption_fits` | noul | The caption says something the script says (when there is one) |
| `clarity` | score 0–4 | How easy it is to follow, heard once |
| `hook` | score 0–4 | How strongly the opening gives a reason to keep watching |
| `difficulty` | score 0–4 | Prior knowledge needed (stored as 1–5) |
| `key_correct` | noul | The marked answer is right according to the script |
| `single_answer` | noul | Exactly one option is right |
| `distractors` | score 0–4 | How believable the wrong options are |
| `tag_N` | noul | A main subject of the script is "{tag}" (writer's tags plus the company's 20 most used) |

Decision (`review`): a 0–100 score weighted towards accuracy (grounded 30, clarity 20, on topic
10, safe 10, hook 10, answer key 10, caption 5, distractors 5), flags for each failed judgement
(probability below 0.5, or score below 2 for clarity, 1.5 for hook and distractors), and a hard cap
below the company's threshold for an unsafe script, an ungrounded script or a wrong answer key, so
averages can never hide them. Tags Jev is at least 60 % sure of are kept (writer's first, then
the company's existing subjects, at most five), which connects new reels to the tags people already
follow. The result is stored on the reel (`reels.ai_review`, `reels.quality_score`) and shown to
reviewers in the library, the editor and the publish screen. It is advisory: people still approve
every reel.

### Job-title relevance (hourly engine job)

For each active job title (normalised), published reels not yet judged are sent in batches of 40,
each reel its own noul question: "Someone working as `role` would use what this reel teaches in
their own job." Results go to `reel_role_fit`. The ranker adds a prior to a person's interest:
`(fit − 0.5) × 2 × 3` interest points, fading linearly to zero over their first 25 signals, so a new
cashier starts from cashier-relevant reels and their own choices take over within weeks. It is
personalisation, so it is off for people who switched personalisation off.

## API

Company admin: `GET/PUT /admin/ai` (routing, plan summary, whose key per provider),
`GET /admin/ai/usage?month=YYYY-MM`, and the existing `/admin/integrations` for the company's own
keys (unknown settings for AI providers are refused). Platform: `GET /platform/me`,
`GET /platform/integrations`, `PUT /platform/integrations/{kind}`, `POST …/test`,
`GET /platform/tenants?month=`, `PUT /platform/tenants/{id}/ai-plan`, `GET /platform/usage.csv`.
Secrets are AES-GCM encrypted at rest and never returned.
