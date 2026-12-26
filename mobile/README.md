# Reelearn mobile

One Flutter app: the employee minute (sign-in, Today, the swipe stack, Saved,
Progress, Settings) and the manager screens (Team readiness, Record a reel),
role-gated by the `role` claim of the signed-in user.

## Run

```sh
cd mobile
flutter pub get                 # also runs gen-l10n (lib/app/l10n/gen/)
flutter run -d ios              # or: flutter run -d android
```

### API base URL and fake mode

| define | default | notes |
|---|---|---|
| `API_BASE` | `http://localhost:8080/v1` | On an Android emulator `localhost` is rewritten to `10.0.2.2` automatically. |
| `API` | `http` | `fake` swaps in the in-memory `FakeApi` (demo data, no server). |

```sh
# against the real API on a device on the same Wi-Fi
flutter run --dart-define=API_BASE=http://192.168.1.20:8080/v1

# no server at all: demo tenant "alwadi", Sara +966500000010 (learner, ar),
# Khalid +966500000002 (manager, en), OTP code 1234
flutter run --dart-define=API=fake
```

Deep link: `reelearn://t/alwadi?inv=<token>` opens sign-in with the company
already resolved (iOS `CFBundleURLSchemes` and the Android intent filter are
registered for the `reelearn` scheme).

## Tests, lint, format

```sh
flutter analyze
dart format --set-exit-if-changed .
flutter test
```

All tests run against `FakeApi`; no network, no fonts, no video platform.

## Layout

```
lib/app          router (go_router), theme (brand tokens), l10n (ARB en/ar/ur), shell
lib/core         api (ReelearnApi, HttpApi, FakeApi, models, Dio interceptors),
                 auth (token store, session), offline (queue, connectivity), errors
lib/features/<auth|today|player|saved|progress|settings|team|record>/{data,domain,presentation}
```

* No business rules in widgets: gating, segments and tallies live in
  `features/player/domain/stack_model.dart`; the recorder state machine in
  `features/record/domain/record_state.dart`.
* No HTTP outside `lib/core/api`.
* Models are hand-written immutable classes with `fromJson`/`toJson`
  (no build_runner step), one per schema in `openapi/openapi.yaml`.
* Telemetry: `POST /me/watch` on arrival and at 90 %, `POST /me/answers` on
  pick, each with a uuid v4 `Idempotency-Key` persisted in the offline queue
  (`shared_preferences`) and replayed once on reconnect.
* Tokens live in `flutter_secure_storage`; a 401 refreshes once and retries.

## Push notifications

Reminders reach the phone through Firebase Cloud Messaging. The repository holds no Firebase
files: the values are passed at build time, and a build without them runs the same, minus
notifications.

One-time setup, in the Firebase console:

1. Create a project and add an Android app (`sa.reelearn.reelearn_mobile`, or whatever
   `applicationId` the release uses) and an iOS app (`sa.reelearn.reelearnMobile`).
2. Upload an APNs authentication key (Apple Developer → Keys) under Project settings →
   Cloud Messaging. Without it iPhones get no token.
3. Give the backend team the service account (Project settings → Service accounts); they
   enter it on the console's Platform page.

Build with the values from Project settings → Your apps:

```sh
flutter build ipa --release --dart-define=API_BASE=https://<api-host>/v1 \
  --dart-define=FIREBASE_PROJECT_ID=<project> --dart-define=FIREBASE_SENDER_ID=<sender> \
  --dart-define=FIREBASE_IOS_API_KEY=<key> --dart-define=FIREBASE_IOS_APP_ID=<app id>
flutter build appbundle --release --dart-define=API_BASE=https://<api-host>/v1 \
  --dart-define=FIREBASE_PROJECT_ID=<project> --dart-define=FIREBASE_SENDER_ID=<sender> \
  --dart-define=FIREBASE_ANDROID_API_KEY=<key> --dart-define=FIREBASE_ANDROID_APP_ID=<app id>
```

* iOS: `Runner.entitlements` declares `aps-environment` as `development`. The App Store
  profile needs the Push Notifications capability, and Xcode sets `production` when it signs
  a distribution build. A simulator gets no token; test on a phone.
* Android 13 and later ask for the notification permission; the plugin adds it to the manifest.
* The app asks once, after sign-in and the welcome screens, and only when the person has
  reminders on with the app as a channel. `lib/core/push/` holds the code.
* The token calls (`getToken`, `onTokenRefresh`) are marked deprecated in favour of
  registering by installation ID. Moving over is one change in the app and one on the server.

## Microsoft sign-in

When a company has connected Microsoft Entra in the console, the sign-in screen shows
"Sign in with Microsoft" under the phone number. One-time codes stay available.

- The app asks the API for the sign-in page (`POST /auth/sso/start` with
  `return_to: reelearn://sso`), opens it in the system browser (`flutter_web_auth_2`:
  ASWebAuthenticationSession on iOS, an Auth Tab on Android), and swaps the one-use ticket it
  comes back with for a session (`POST /auth/sso/exchange`).
- **iOS** needs no setup: the system shows "Reelearn wants to use microsoftonline.com to sign
  in" before the browser opens.
- **Android** receives `reelearn://sso` through the `CallbackActivity` entry in
  `android/app/src/main/AndroidManifest.xml`. It is limited to the host `sso`, so company
  links (`reelearn://t/...`) still open the app itself.
- Nothing is configured in the app. The company's Entra app needs only the server's redirect
  URI; see `docs/ai-providers.md`.

## Release signing (Android)

Release builds read the upload keystore from `android/key.properties` (copy
`android/key.properties.example`; the file and any `*.jks` are ignored by git) or, in
CI, from `ANDROID_KEYSTORE_PATH`, `ANDROID_KEYSTORE_PASSWORD`, `ANDROID_KEY_ALIAS` and
`ANDROID_KEY_PASSWORD`. With neither set, a release build falls back to the debug key
and prints a warning; that build is for local runs only.

```sh
keytool -genkey -v -keystore android/upload-keystore.jks -keyalg RSA -keysize 2048 \
  -validity 10000 -alias upload
flutter build appbundle --release --dart-define=API_BASE=https://<api-host>/v1
```
