import { expect, test } from "@playwright/test";
import { DEMO, resetMockDb, signIn } from "./helpers";

test.describe("learner profiles", () => {
  test("profiles are off until an admin confirms employees were told, then open per person", async ({ page }) => {
    await resetMockDb(page);
    await signIn(page, DEMO.admin);
    await page.goto("/profiles");
    await expect(page.getByRole("heading", { name: "Learner profiles", exact: true })).toBeVisible();

    // Off: the company view has no names.
    await expect(page.getByTestId("profiles-switch")).toContainText("Off");
    await expect(page.getByTestId("level-champion")).toContainText("3");
    await expect(page.getByTestId("level-steady")).toContainText("Under 3");
    await expect(page.getByText("Sara Al-Qahtani")).toHaveCount(0);

    // Switching on needs both confirmations.
    await page.getByRole("button", { name: "Switch on" }).click();
    const dialog = page.getByRole("dialog");
    const confirm = dialog.getByRole("button", { name: "Switch on" });
    await expect(confirm).toBeDisabled();
    await dialog.getByLabel(/We have told employees/).check();
    await expect(confirm).toBeDisabled();
    await dialog.getByLabel(/plan learning content and timing only/).check();
    await confirm.click();
    await expect(page.getByText("Individual profiles switched on")).toBeVisible();
    await expect(page.getByTestId("profiles-switch")).toContainText("On since");

    // The people list, filtered to those likely to drop off.
    await expect(page.getByText("Sara Al-Qahtani")).toBeVisible();
    await page.getByLabel("Show").selectOption("at_risk");
    await expect(page.getByText("Rizwan Ahmed")).toBeVisible();
    await expect(page.getByText("Sara Al-Qahtani")).toHaveCount(0);
    await page.getByLabel("Show").selectOption("all");

    // One profile: interests, preferred length, rhythm; no answers anywhere.
    await page.getByRole("row", { name: /Sara Al-Qahtani/ }).getByRole("button", { name: "Open profile" }).click();
    const body = page.getByTestId("profile-body");
    await expect(body).toContainText("Not for appraisals");
    await expect(body).toContainText("Based on 212 signals");
    await expect(body).toContainText("Chose to follow");
    await expect(body).toContainText("Inferred");
    await expect(body).toContainText("Under 20 seconds");
    await expect(body).toContainText("Finishes most");
    await expect(body).toContainText("Mostly in the morning; best reached around 08:00.");
    await expect(body).toContainText("Finisher.");
    await page.getByRole("dialog").getByRole("button", { name: "Close" }).click();

    // Someone who turned personalisation off has nothing to show.
    await page.getByRole("row", { name: /Fatimah Noor/ }).getByRole("button", { name: "Open profile" }).click();
    await expect(page.getByTestId("profile-opted-out")).toBeVisible();
    await page.getByRole("dialog").getByRole("button", { name: "Close" }).click();

    // Both the switch and each view are in the audit log.
    await page.goto("/audit");
    await expect(page.getByText("profile.view").first()).toBeVisible();
    await expect(page.getByText("profiles.update")).toBeVisible();
  });
});
