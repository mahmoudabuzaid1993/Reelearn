import { expect, test } from "@playwright/test";
import { DEMO, resetMockDb, signIn, signOut } from "./helpers";

test.describe("Microsoft sign-in, Jisr sync and paid topic packs", () => {
  test("a company connects Microsoft sign-in, and its people can then sign in with Microsoft", async ({ page }) => {
    await resetMockDb(page);
    await signIn(page, DEMO.admin);
    await page.goto("/settings");

    const row = page.getByTestId("integration-sso_entra");
    await row.getByRole("button", { name: "Connect" }).click();
    const dialog = page.getByRole("dialog");
    await expect(dialog.getByTestId("integration-note")).toContainText("/v1/auth/sso/callback");
    await dialog.getByLabel("Directory (tenant) ID").fill("11111111-2222-3333-4444-555555555555");
    await dialog.getByLabel("Application (client) ID").fill("66666666-7777-8888-9999-000000000000");
    await dialog.getByLabel("Client secret").fill("test-client-secret");
    await dialog.getByRole("button", { name: "Save" }).click();
    await expect(row).toContainText("Connected");

    await signOut(page);
    const microsoft = page.getByRole("button", { name: "Sign in with Microsoft" });
    await expect(microsoft).toBeVisible();
    // One-time codes stay available next to it.
    await expect(page.getByRole("button", { name: "Send code" })).toBeVisible();

    await microsoft.click();
    await expect(page).toHaveURL(/\/dashboard/, { timeout: 30_000 });
    await page.reload();
    await expect(page).toHaveURL(/\/dashboard/);
  });

  test("the sign-in landing page shows why a Microsoft sign-in failed and leads back", async ({ page }) => {
    await resetMockDb(page);
    await page.goto("/sso?sso_error=Your%20Microsoft%20account%20is%20not%20on%20the%20people%20list.");
    await expect(page.getByRole("heading", { name: "Microsoft sign-in did not finish" })).toBeVisible();
    await expect(page.getByText("Your Microsoft account is not on the people list.")).toBeVisible();
    await page.getByRole("link", { name: "Back to sign in" }).click();
    await expect(page).toHaveURL(/\/signin/);

    await page.goto("/sso?sso_ticket=already-used");
    await expect(page.getByRole("heading", { name: "Microsoft sign-in did not finish" })).toBeVisible();
    await expect(page.getByText("This sign-in has expired or was already used.")).toBeVisible();
  });

  test("Jisr is connected, synced on demand, and the result names who was skipped", async ({ page }) => {
    await resetMockDb(page);
    await signIn(page, DEMO.admin);
    await page.goto("/settings");

    const row = page.getByTestId("integration-hris_jisr");
    await expect(row.getByRole("button", { name: "Sync now" })).toHaveCount(0);
    await row.getByRole("button", { name: "Connect" }).click();
    const dialog = page.getByRole("dialog");
    await expect(dialog.getByTestId("integration-note")).toContainText("once a day");
    await dialog.getByLabel("Jisr address").fill("alwadi");
    await dialog.getByLabel("API key", { exact: true }).fill("test-jisr-key");
    await dialog.getByLabel("API secret", { exact: true }).fill("test-jisr-secret");
    await dialog.getByRole("button", { name: "Save" }).click();
    await expect(row).toContainText("Connected");
    await expect(row).toContainText("Also runs once a day.");

    await row.getByRole("button", { name: "Sync now" }).click();
    const report = page.getByTestId("sync-report");
    await expect(report.getByTestId("sync-seen")).toContainText("42");
    await expect(report.getByTestId("sync-created")).toContainText("3");
    await expect(report.getByTestId("sync-updated")).toContainText("5");
    await expect(report.getByTestId("sync-deactivated")).toContainText("1");
    await expect(report.getByTestId("sync-reactivated")).toContainText("0");
    await expect(report).toContainText("Faisal Al-Harbi");
    await expect(report).toContainText("no work e-mail or mobile number in Jisr");
  });

  test("a company buys a pack by bank transfer; the operator marks it paid and the pack unlocks", async ({ page }) => {
    await resetMockDb(page);
    await signIn(page, DEMO.admin);
    await page.goto("/packs");

    // The free pack still installs without paying.
    const free = page.getByTestId("pack-retail-essentials");
    await expect(free.getByTestId("pack-price")).toHaveText("Free");
    await expect(free.getByRole("button", { name: "Install" })).toBeVisible();

    const card = page.getByTestId("pack-customer-service");
    await expect(card.getByTestId("pack-price")).toContainText(/Total SAR\s1,150\.00/);
    await expect(card.getByTestId("pack-price")).toContainText(/SAR\s1,000\.00 before VAT/);
    await expect(card.getByTestId("pack-price")).toContainText(/VAT SAR\s150\.00/);
    await expect(card.getByRole("button", { name: "Install" })).toHaveCount(0);
    // No payment account is set up, so only bank transfer is offered.
    await expect(card.getByRole("button", { name: "Pay by card" })).toHaveCount(0);
    await expect(card).toContainText("The tax invoice is sent separately");

    await card.getByRole("button", { name: "Pay by bank transfer" }).click();
    const order = card.getByTestId("pack-order");
    await expect(order).toContainText(/Order RL-[A-Z0-9]{8}/);
    await expect(order).toContainText(/To pay: SAR\s1,150\.00/);
    await expect(order).toContainText("Reelearn will send you the transfer details.");
    await expect(order.getByRole("button", { name: "Check payment" })).toHaveCount(0);
    await expect(order.getByRole("button", { name: "Cancel order" })).toBeVisible();
    const reference = (await order.textContent())!.match(/RL-[A-Z0-9]{8}/)![0];

    // The operator sees the order and confirms the money arrived.
    await page.goto("/platform");
    await page.getByRole("tab", { name: "Topic packs" }).click();
    await expect(page.getByTestId("platform-pack-customer-service").getByTestId("pack-price")).toContainText(/SAR\s1,000\.00/);
    const line = page.getByTestId(`order-${reference}`);
    await expect(line).toContainText("Customer service");
    await expect(line).toContainText("Bank transfer");
    await expect(line).toContainText("Waiting for payment");
    await line.getByRole("button", { name: "Mark paid" }).click();
    const confirm = page.getByRole("dialog");
    await confirm.getByLabel("Note").fill("Transfer seen in the bank statement");
    await confirm.getByRole("button", { name: "Payment received" }).click();
    await expect(line).toContainText("Paid");
    await expect(line.getByRole("button", { name: "Mark paid" })).toHaveCount(0);

    // Back in the company: the pack is theirs to install.
    await page.goto("/packs");
    const bought = page.getByTestId("pack-customer-service");
    await expect(bought).toContainText("Bought");
    await expect(bought.getByTestId("pack-order")).toHaveCount(0);
    await bought.getByRole("button", { name: "Install" }).click();
    await page.getByRole("dialog").getByRole("button", { name: "Install pack" }).click();
    await expect(bought).toContainText("Installed on");
  });

  test("the operator prices a pack and sets up card payment; the company pays by card", async ({ page }) => {
    await resetMockDb(page);
    await signIn(page, DEMO.admin);
    await page.goto("/platform");

    const payments = page.getByTestId("platform-payments");
    await payments.getByRole("button").last().click();
    const keys = page.getByRole("dialog");
    await expect(keys.getByTestId("platform-note")).toContainText("/v1/webhooks/moyasar");
    await keys.getByLabel("Moyasar secret key").fill("sk_test_placeholder");
    await keys.getByRole("button", { name: "Save" }).click();
    await expect(payments).toContainText("Connected");

    await page.getByRole("tab", { name: "Topic packs" }).click();
    const pack = page.getByTestId("platform-pack-customer-service");
    await pack.getByRole("button", { name: "Set price" }).click();
    const price = page.getByRole("dialog");
    await price.getByLabel("Price").fill("0.5");
    await price.getByRole("button", { name: "Save" }).click();
    await expect(price.getByText("Enter 0 for free, or SAR 1 or more.")).toBeVisible();
    await price.getByLabel("Price").fill("200");
    await price.getByRole("button", { name: "Save" }).click();
    await expect(pack.getByTestId("pack-price")).toContainText(/SAR\s200\.00/);

    await page.goto("/packs");
    const card = page.getByTestId("pack-customer-service");
    await expect(card.getByTestId("pack-price")).toContainText(/Total SAR\s230\.00/);
    await card.getByRole("button", { name: "Pay by card" }).click();
    // The mock payment page is the way back; the console then asks whether the order was paid.
    await expect(card.getByTestId("pack-notice")).toHaveText("Payment received. You can install the pack now.", { timeout: 30_000 });
    await expect(page).toHaveURL(/\/packs$/);
    await expect(card.getByRole("button", { name: "Install" })).toBeVisible();
  });
});
