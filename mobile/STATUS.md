# Mobile status

Last verified 2026-11-04 on this machine with Flutter 3.47.9 (stable) / Dart 3.11.

| Check | Result |
|---|---|
| `tool/scaffold.sh` (flutter create ios+android, deep link `reelearn://t/<slug>`, camera/mic permissions) | done |
| `flutter pub get` | resolves |
| `dart format --set-exit-if-changed lib test` | clean |
| `flutter analyze` | no issues |
| `flutter test` | 52 tests passing |

## Screens

| Route | Screen | State | Tests |
|---|---|---|---|
| `/signin` | Sign-in: company code / deep link, +966 phone, "Send my code on WhatsApp", OTP, lockout | done | `signin_flow_test` (OTP 1234 succeeds, wrong code with attempts left, 5 wrong codes lock, unknown company/phone messages, deep-link slug skips the company step) |
| `/welcome` | First open: 3 promises, slot picker, "Start my first minute" (PATCH /me) | done | session `needsWelcome` covered in the sign-in test |
| `/today` | Plan summary, streak chip, yesterday line, empty / done states | done | `today_screens_test` |
| `/today/play` | **The swipe stack** (reel, question, question_only, done cards) | done | `swipe_stack_test` (renders, forward gating toast and stays, answered allows forward, backward always, done card last with nothing after, reduced motion, segment states, 90 % watch event once, close, RTL), `stack_model_test`, `question_card_test` (pick once, mint reveal, no red anywhere in the tree, offline note) |
| `/today/done` | Done summary (mint check, remembered X of N, streak, freeze note, Back to work, Saved) | done | `today_screens_test` |
| `/today/series/:id` | Series: progress ("3 of 7"), reels in order with done ticks, Start / Continue, "Series complete" | done | `series_test` |
| `/today/series/:id/play` | A series in the swipe stack: next unfinished reel, its question, the one after, then an end card (complete only when the API says so; never loops) | done | `series_test` |
| `/settings/profile` | "Your learning profile", with "How you tend to decide" (two-pole bar per axis, decisions count, who can see it, not a rating) | done | `my_profile_test`, `decision_style_test` |
| `/saved` | Grid, search, topic chips, saved-only, save toggles, anonymous "Ask for a reel" | done | — |
| `/progress` | "You remember N %" headline, weekly bars, by topic, milestones | done | — |
| `/settings` | Language ar/en/ur/bn, slot, channel, captions, reminders, streak freeze, extra reels, pause 2 weeks, "What Al Wadi Retail can see", data export, sign out | done | `settings_test` (patch captions/language/channel, pause/resume, export) |
| `/team` | Readiness per member per topic (ready / not yet / not started), team recall %, nudge once per person per day | done | `team_test` (rendering, nudge sends once then disabled, API skips repeats) |
| `/team/record` | 60 s recording with 3-2-1 countdown, 3-line teleprompter, consent checkbox, pre-signed PUT upload, submit | done (camera path needs a device) | `record_state_test` (state machine) |

## Core

| Piece | State | Tests |
|---|---|---|
| Models for every schema in the contract (hand-written `fromJson`/`toJson`) | done | exercised by every test through `FakeApi` |
| `ReelearnApi` interface, `HttpApi` (Dio), `FakeApi` (deterministic demo data: Al Wadi, Sara, Khalid, the three plan items, team of four) | done | — |
| Dio interceptors: request id, idempotency safety net, auth + single-flight refresh on 401 | done | `auth_interceptor_test` |
| Offline queue (shared_preferences), replay once on reconnect, stable idempotency keys, 4xx drop | done | `offline_queue_test` |
| Telemetry: watch on arrival + 90 %, answer on pick, offline answer queued with "answer saved" note | done | same file |
| Session (secure-storage tokens, cached profile, welcome once per device), go_router redirects, role-gated manager routes | done | — |
| Localisation en / ar / ur (bn falls back to en), RTL mirroring | done | `l10n_test` |

## Run

```bash
flutter run --dart-define=API=fake          # no backend needed
flutter run --dart-define=API_BASE_URL=http://10.0.2.2:8080/v1   # Android emulator against the local API
```

## Verified on a simulator (2026-12-09)

Built for the iOS simulator (iPhone 17 Pro, iOS 26.3) and run against the live local API: company
lookup, phone sign-in with the development code, the welcome screen, Today, the reel player, the
question card (the answer is saved and the next review date comes back), and Progress. Arabic
right-to-left sign-in renders correctly. This run found and fixed a crash when the player opened
(a provider was changed while the screen was building), cut-off labels on the player's side rail,
a code hint that said four digits (production codes have six) and "1 days" on Progress.

## Decision reels, colleagues' choices, listening with the phone locked (2026-12-25)

- Decision reels: "Your call" chip on the reel and in lists; on the question card choose, then "What happens next" + a gentle line, the strongest option marked, then "What policy says", then "See it done well" (the outcome clip over the card). Lesson reels are unchanged. `decision_card_test`.
- "How colleagues chose": a thin bar per option after answering, hidden when the API sends no shares. Same test file.
- Listen only keeps playing when the app leaves the foreground (`playbackOnLifecycle` in `video_reel_media.dart`, `UIBackgroundModes: audio` in `Info.plist`). `listen_only_lifecycle_test` covers the rule, not a real phone.

## Not yet verified

- Listen only with the phone locked, on a real iPhone and a real Android phone. iOS: the rule, the audio session and the background mode are in place, but only a device shows whether iOS keeps the sound going after the lock. Android: there is no foreground service, so the sound continues only while Android keeps the app's process running; expect it to finish the current reel in most cases and to be cut on phones with aggressive battery saving. No lock-screen controls on either platform.

- Push notifications on a real phone. The app's side (asking once, registering the device, removing it on sign-out or when reminders go off, opening the reels on a tap) is covered by `push_controller_test`; a notification has never arrived on a device, because that needs a Firebase project, an APNs key and a physical phone. The Android notification icon has not been seen either.
- Video playback with a real reel: the demo data's media files are placeholders, so the player shows no picture.
- Camera recording (the simulator has no camera) and anything on a physical phone.
- The Android build: this machine has no Android SDK.
- Saved, Settings, "Keep going" and the manager screens on a device (covered by widget tests only).

## Learning engine (2026-11-09)

- Practice ("Keep going") on the same swipe stack with reason lines, pause cards and an end card; "Not for me", send to a colleague, quick-skip and rewatch signals; "Your topics" with follow, mute and the personalisation switch; tests for the controller and screens.

## Push notifications (2026-12-25)

- `lib/core/push/`: `PushService` (Firebase Cloud Messaging, or nothing when the build has no Firebase values) and `PushController`, which keeps `PUT /me/push-token` in step with sign-in, the welcome screens, the reminders switch, the channel and sign-out.
- iOS: `Runner.entitlements` (`aps-environment`) and the `remote-notification` background mode. Android: a one-colour status-bar icon and its accent colour.
- Tests: 9 in `test/core/push_controller_test.dart`.
