# Web console status

Last verified 2026-11-04 on this machine (Node 24, pnpm 10, Playwright chromium).

| Check | Result |
|---|---|
| `pnpm lint` (eslint, zero warnings) | clean |
| `pnpm typecheck` | clean |
| `pnpm test` (vitest) | 12 files, 43 tests passing |
| `pnpm e2e` (Playwright, mock API) | 13 scenarios passing |

## Screens

| Route | Screen (canvas id) | State | Covered by |
|---|---|---|---|
| `/signin` | OTP sign-in by e-mail, dev code 1234 | done | e2e: anonymous redirect, wrong code shows problem + request id |
| `/signup` | A01 Create workspace | done | e2e: validation, hand-off to OTP |
| `/onboarding/topics` | A02 Topics & people | done | e2e: renders |
| `/onboarding/delivery` | A03 Delivery & schedule | done | e2e: renders |
| `/dashboard` | A04 Dashboard | done | e2e: fixture numbers |
| `/studio/new` | S01 Pick a source | done | e2e: full studio flow |
| `/studio/jobs/new` | S02 Generation setup with credit quote | done | unit: quote arithmetic; e2e |
| `/studio/jobs/[id]` | S03 Generating (SSE, polling fallback) | done | unit: job-status hook; e2e: retry failed step |
| `/studio/jobs/[id]/storyboard` | S04 Storyboard | done | e2e |
| `/studio/sources/[id]/moments` | S05 Podcast cut | done | e2e: consent required |
| `/studio/reels/[id]` | S06 Reel editor with phone preview | done | e2e |
| `/studio/reels/[id]/publish` | S07 Approvals + publish | done | unit: approval gating; e2e: blocked until both approvals |
| `/studio` | Studio home (sources, jobs) | done | — |
| `/topics` | R01 Topics & channels matrix | done | unit: matrix reducer; e2e |
| `/library` | R02 Reel library | done | e2e: filters, search, awaiting states |
| `/people` | R03 People, groups, CSV import dry-run | done | unit: CSV parsing; e2e |
| `/reports` | R04 Reports & HRDF export | done | e2e |
| `/settings` | R05 Integrations, residency, credits | done | e2e |
| `/audit` | Audit log | done | e2e |
| Arabic RTL | `ar` locale mirrors the console | done | unit: direction + tabs RTL; e2e |

## API paths used

All data access goes through the generated client (`src/lib/api`, from `../openapi/openapi.yaml`): auth (`/auth/*`, `/tenants`), `/admin/tenant`, `/admin/dashboard`, `/admin/users*`, `/admin/groups*`, `/admin/topics*`, `/admin/uploads`, `/admin/sources*`, `/admin/generation-jobs*`, `/admin/reels*`, `/admin/reports/*`, `/admin/exports*`, `/admin/integrations*`, `/admin/audit`.

## Verified against the live API (2026-12-09)

With `NEXT_PUBLIC_API_MOCK=false` and the API and worker running locally: e-mail sign-in, the
dashboard, topics, library, people, reports, learning engine, audit, platform, settings, and the
studio from generation setup through a live quote, a job run by the worker, the storyboard, the reel
editor and the publish page. No failed requests. This run found and removed the People page's HRIS
sync tab, which called an endpoint that only the mock had, and replaced the hard-coded narration
voices with the list from `GET /admin/voices`.

## Not yet verified

- Uploading a file as a source, the podcast moments page, CSV import and the HRDF export against the live API (browser tests cover them against the mock).

## Learning engine (2026-11-09)

- Learning engine page (`/engine`): intensity presets, value-model weights, practice, discovery, learning and reminder settings, and an insights tab; mock handlers; vitest for the settings logic and Playwright for preset, tuning and insights.

## AI providers and the platform page (2026-11-10)

- Settings → AI: writer choice, TypeSafe Jev quality check and threshold, role matching, tag check; whose key each provider uses with the plan's budget meter; monthly usage with cost by key source. Key dialogs take models, endpoints and optional prices.
- Platform page (`/platform`, shown only to platform operators): platform keys and prices, companies with usage, billable amounts and budget, plan editor, invoice CSV download.
- Quality badge in the library and the check's flags in the reel editor and publish screen.
- Verified: lint and typecheck clean, vitest 14 files / 54 tests, Playwright 18 scenarios (3 new in `e2e/ai.spec.ts`).

## Decision reels, series, topic packs and decision styles (2026-12-25)

- Reel editor: Lesson/Decision format; per-option consequence, grade and decision traits; "What policy says"; outcome script and clip. Studio setup sends the format to the quote and the job.
- Series (`/series`, `/series/[id]`): create, order, publish, archive. Topic packs (`/packs`) for companies, and a "Topic packs" tab on the Platform page for operators.
- Learner profiles: a separate "Decision styles" switch and a "How they tend to decide" section on a person's profile.
- Verified: lint and typecheck clean, vitest 18 files / 85 tests, Playwright 26 scenarios. Against the live API by hand: series list, packs page, pack create/publish/delete on the Platform tab, the profiles switches and a decision reel in the editor.
- Not checked against the live API: installing a pack, saving a decision reel, the series editor's reorder, a filled decision style. The phone preview does not show the consequence, policy or outcome steps.

## Push notifications (2026-12-25)

- Platform page: a "Push notifications" key card (Firebase project ID, service account e-mail, private key) with Test. It is not offered under a company's Settings → Integrations, because the key is the platform's.
