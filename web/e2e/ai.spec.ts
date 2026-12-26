import { expect, test } from "@playwright/test";
import { DEMO, resetMockDb, signIn } from "./helpers";

test.describe("AI providers", () => {
  test("company admin routes the writer, sees whose key is used, and adds its own key", async ({ page }) => {
    await resetMockDb(page);
    await signIn(page, DEMO.admin);
    await page.goto("/settings");
    await page.getByRole("tab", { name: "AI" }).click();

    await expect(page.getByRole("heading", { name: "Who does what" })).toBeVisible();
    await expect(page.getByTestId("access-ai_claude")).toContainText("Your key");
    await expect(page.getByTestId("access-ai_typesafe")).toContainText("Reelearn's key");
    await expect(page.getByTestId("access-asr")).toContainText("Not set up");
    await expect(page.getByTestId("ai-plan")).toContainText("this month");

    await page.getByLabel("Writer").selectOption("claude");
    await page.getByRole("button", { name: "Save" }).first().click();
    await expect(page.getByText("AI settings saved")).toBeVisible();

    await page.getByTestId("access-ai_typesafe").getByRole("button", { name: "Add your key" }).click();
    await page.getByLabel("API key").fill("ts-company-key");
    await page.getByRole("dialog").getByRole("button", { name: "Save" }).click();
    await expect(page.getByTestId("access-ai_typesafe")).toContainText("Your key");

    await expect(page.getByRole("cell", { name: "Checking" })).toBeVisible();
    await expect(page.getByText("On Reelearn's key")).toBeVisible();
  });

  test("only integrations that work can be set up; e-mail and video keys have their real fields", async ({ page }) => {
    await resetMockDb(page);
    await signIn(page, DEMO.admin);
    await page.goto("/settings");

    const planned = page.getByTestId("integration-hris_bayzat");
    await expect(planned).toContainText("Coming soon");
    await expect(planned).toContainText("Bayzat does not publish an API yet");
    await expect(planned.getByRole("button")).toHaveCount(0);
    for (const kind of ["sso_entra", "hris_jisr", "teams", "ai_veo", "storage"]) {
      const row = page.getByTestId(`integration-${kind}`);
      await expect(row).toContainText("Not connected");
      await expect(row.getByRole("button", { name: "Connect" })).toBeVisible();
    }
    // Keys only the platform holds are not offered to a company.
    await expect(page.getByTestId("integration-push")).toHaveCount(0);
    await expect(page.getByTestId("integration-payments")).toHaveCount(0);

    const email = page.getByTestId("integration-email");
    await expect(email).toContainText("Not connected");
    await email.getByRole("button", { name: "Connect" }).click();
    const dialog = page.getByRole("dialog");
    await dialog.getByLabel("SMTP server").fill("smtp.alwadi.example");
    await dialog.getByLabel("From address").fill("learn@alwadi.example");
    await dialog.getByLabel(/^Password/).fill("p4ss");
    await dialog.getByRole("button", { name: "Save" }).click();
    await expect(email).toContainText("Connected");
    await expect(email).toContainText("smtp.alwadi.example");
    await expect(email).not.toContainText("p4ss");

    await page.getByTestId("integration-ai_higgsfield").getByRole("button", { name: "Configure" }).click();
    await expect(dialog.getByLabel("API key")).toBeVisible();
    await expect(dialog.getByLabel("Key secret")).toBeVisible();
    await expect(dialog).toContainText("kling-video/v3.0/pro/text-to-video");
    await dialog.getByRole("button", { name: "Cancel" }).click();

    await page.getByTestId("integration-whatsapp").getByRole("button", { name: "Configure" }).click();
    await expect(dialog.getByLabel(/Template: sign-in code/)).toBeVisible();
    await expect(dialog.getByLabel(/App secret/)).toBeVisible();
    await expect(dialog.getByLabel(/Webhook verify token/)).toBeVisible();
  });

  test("platform operator sets a platform key and a company's AI plan", async ({ page }) => {
    await resetMockDb(page);
    await signIn(page, DEMO.admin);
    await page.goto("/platform");
    await expect(page.getByRole("heading", { name: "Platform", exact: true })).toBeVisible();
    await expect(page.getByRole("link", { name: "Platform", exact: true })).toBeVisible();

    await page.getByTestId("platform-ai_claude").getByRole("button", { name: "Configure" }).click();
    await page.getByLabel("API key").fill("sk-platform");
    await page.getByLabel(/Price per million input tokens/).fill("3");
    await page.getByRole("dialog").getByRole("button", { name: "Save" }).click();
    await expect(page.getByText("Platform key saved")).toBeVisible();
    await expect(page.getByTestId("platform-ai_claude")).toContainText("Connected");

    await page.getByRole("tab", { name: "Companies" }).click();
    const row = page.getByTestId("tenant-alwadi");
    await expect(row).toContainText("+20%");
    await row.getByRole("button", { name: "Edit plan" }).click();
    await page.getByLabel(/Markup on platform-key cost/).fill("900");
    await page.getByRole("dialog").getByRole("button", { name: "Save" }).click();
    await expect(page.getByText("Enter 0 to 500.")).toBeVisible();
    await page.getByLabel(/Markup on platform-key cost/).fill("35");
    await page.getByRole("dialog").getByRole("button", { name: "Save" }).click();
    await expect(page.getByText("Plan saved")).toBeVisible();
    await expect(row).toContainText("+35%");
    await expect(page.getByTestId("tenant-nakheel-clinics")).toContainText("Own keys only");
  });

  test("reviewers see the TypeSafe Jev check on drafts", async ({ page }) => {
    await resetMockDb(page);
    await signIn(page, DEMO.admin);
    await page.goto("/library?status=in_review");
    await expect(page.getByText("52/100").first()).toBeVisible();
    await expect(page.getByText("Needs a careful look").first()).toBeVisible();
    await page.getByRole("link", { name: /ladder/i }).first().click();
    await expect(page.getByTestId("quality-card")).toContainText("Answer key looks wrong");
  });
});
