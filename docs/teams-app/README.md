# Teams app for Reelearn notifications

Reelearn reaches people in Microsoft Teams with activity notifications. Microsoft only allows
that for a Teams app that exists in the customer's Teams, so each customer uploads one.

1. In Entra, register an app (or reuse the one made for Microsoft sign-in). Give it the
   **application** permissions `TeamsActivity.Send`, `User.Read.All` and
   `TeamsAppInstallation.ReadWriteSelfForUser.All`, and grant admin consent. Create a client secret.
2. Copy `manifest.json`. Replace every `REPLACE…` value: a new GUID for `id`, the Entra client
   ID in `webApplicationInfo`, and the address where the Reelearn web app is served. Add two
   icons, `color.png` (192×192) and `outline.png` (32×32, white on transparent). The new logo
   files are in `brand/v2/logo`.
3. Zip the three files and upload the package in Teams admin centre → Manage apps → Upload.
4. In Reelearn, **Settings → Integrations → Microsoft Teams**: enter the directory ID, the
   client ID, the client secret and the manifest's `id` as the Teams app ID. Press **Test**.
5. Set a person's delivery channel to Teams. Their daily minute and reminders now arrive there.

Notes:

- The notification uses Teams' built-in `systemDefault` activity type, so the manifest lists no
  activity types of its own.
- Reelearn installs the app for a person the first time Teams refuses a notification for them.
- Notifications on Teams mobile need the app allow-listed by Microsoft.
- This has been tested against a mock of Microsoft Graph only. The first customer's tenant is
  the real test.
