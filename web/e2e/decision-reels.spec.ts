import { expect, test } from "@playwright/test";
import { DEMO, resetMockDb, signIn } from "./helpers";

const DECISION_REEL = "00000000-0000-4000-8000-000500000008";

test.describe("decision reels", () => {
  test("edits a decision reel's options, grades, traits and outcome", async ({ page }) => {
    await resetMockDb(page);
    await signIn(page, DEMO.admin);

    // The library marks decision reels.
    await page.goto("/library");
    const row = page.getByRole("row", { name: /No receipt, and a queue behind them/ });
    await expect(row.getByText("Decision", { exact: true })).toBeVisible();
    await expect(page.getByRole("row", { name: /Greet within ten seconds/ }).getByText("Decision", { exact: true })).toHaveCount(0);
    await row.getByRole("link", { name: "No receipt, and a queue behind them" }).click();
    await expect(page).toHaveURL(new RegExp(`/studio/reels/${DECISION_REEL}$`), { timeout: 30_000 });

    // Decision fields: consequence, grade and traits per option, and the policy line.
    await expect(page.getByRole("radio", { name: "Decision" })).toBeChecked();
    await expect(page.getByRole("textbox", { name: "What policy says" })).toHaveValue(/store credit at the current price/);
    await expect(page.getByLabel("Rendered outcome clip")).toBeVisible();
    const a = page.getByTestId("decision-option-A");
    const b = page.getByTestId("decision-option-B");
    const c = page.getByTestId("decision-option-C");
    await expect(b.getByLabel("How good is B")).toBeDisabled();
    await expect(b.getByLabel("How good is B")).toHaveValue("best");
    await expect(a.getByLabel("How good is A")).toHaveValue("poor");

    // At most two traits: with two chosen the others cannot be switched on.
    await expect(a.getByRole("button", { name: "By the book" })).toHaveAttribute("aria-pressed", "true");
    await expect(a.getByRole("button", { name: "Direct", exact: true })).toHaveAttribute("aria-pressed", "true");
    await expect(a.getByRole("button", { name: "Cautious" })).toBeDisabled();
    await a.getByRole("button", { name: "Direct", exact: true }).click();
    await a.getByRole("button", { name: "Cautious" }).click();
    await expect(a.getByRole("button", { name: "Cautious" })).toHaveAttribute("aria-pressed", "true");
    await expect(a.getByRole("button", { name: "Bold" })).toBeDisabled();

    await a.getByLabel("How good is A").selectOption("acceptable");
    await a.getByLabel("What happens next (A)").fill("The customer leaves without the kettle, but understands the rule.");

    // Every option of a decision reel needs a consequence.
    await c.getByLabel("What happens next (C)").fill("");
    await page.getByRole("button", { name: "Save", exact: true }).click();
    await expect(c.getByText("Say what happens next when this option is chosen.")).toBeVisible();
    await c.getByLabel("What happens next (C)").fill("The queue moves, but the till is short tonight.");

    // Changing the outcome script means the clip has to be rendered again.
    await page.getByLabel("Outcome script").fill("You offer store credit for today's price, calmly, and the queue keeps moving.");
    await expect(page.getByTestId("outcome-card")).toContainText("The outcome script changed");
    await expect(page.getByLabel("Rendered outcome clip")).toHaveCount(0);

    await page.getByRole("button", { name: "Save", exact: true }).click();
    await expect(page.getByText("Reel saved")).toBeVisible();

    // Saved: the values come back from the API, and the old clip is gone until the visual is rendered again.
    await page.reload();
    const a2 = page.getByTestId("decision-option-A");
    await expect(a2.getByLabel("What happens next (A)")).toHaveValue("The customer leaves without the kettle, but understands the rule.");
    await expect(a2.getByLabel("How good is A")).toHaveValue("acceptable");
    await expect(a2.getByRole("button", { name: "Cautious" })).toHaveAttribute("aria-pressed", "true");
    await expect(a2.getByRole("button", { name: "Direct", exact: true })).toHaveAttribute("aria-pressed", "false");
    await expect(page.getByTestId("outcome-card")).toContainText("not rendered yet");
    await page.getByTestId("outcome-card").getByRole("button", { name: "Render visual" }).click();
    await expect(page.getByLabel("Rendered outcome clip")).toBeVisible();

    // Back to a lesson: the decision fields go away.
    await page.getByRole("radio", { name: "Lesson" }).check();
    await expect(page.getByTestId("decision-option-A")).toHaveCount(0);
    await expect(page.getByLabel("Explanation (optional)")).toBeVisible();
  });

  test("a decision generation shows the two-clip note and about twice the video cost", async ({ page }) => {
    await resetMockDb(page);
    await signIn(page, DEMO.admin);
    await page.goto(`/studio/jobs/new?source=${DEMO.handbookSourceId}`);
    await expect(page.getByTestId("quote-total")).toHaveText("63 credits");
    await expect(page.getByTestId("decision-cost-note")).toHaveCount(0);

    await page.getByRole("radio", { name: "Decision" }).check();
    await expect(page.getByTestId("decision-cost-note")).toContainText("needs two clips");
    // 3 avatar reels: the render line doubles from 36 to 72 credits.
    await expect(page.getByTestId("quote-total")).toHaveText("99 credits");

    await page.getByLabel("I have checked the quote and want to start").check();
    await page.getByRole("button", { name: "Start generation" }).click();
    await expect(page).toHaveURL(/\/studio\/jobs\/[0-9a-f-]+$/);
    await expect(page.getByText("3 reels ready for review")).toBeVisible({ timeout: 30_000 });
    // The three new drafts plus the seeded one are decision reels.
    await page.goto("/library?status=draft");
    await expect(page.getByText("Decision", { exact: true })).toHaveCount(4);
  });
});
