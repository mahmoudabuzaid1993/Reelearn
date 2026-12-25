import { expect, test } from "@playwright/test";
import { DEMO, resetMockDb, signIn } from "./helpers";

test.describe("series", () => {
  test("creates a series, orders its reels and publishes it once two are published", async ({ page }) => {
    await resetMockDb(page);
    await signIn(page, DEMO.admin);
    await page.getByRole("link", { name: "Series", exact: true }).click();
    await expect(page.getByRole("heading", { name: "Series", exact: true })).toBeVisible();

    const seeded = page.getByRole("row", { name: /First week in the store/ });
    await expect(seeded).toContainText("Published");
    await expect(seeded.getByRole("cell").nth(2)).toHaveText("3");
    await expect(seeded.getByRole("cell").nth(3)).toHaveText("2");

    // Create a draft.
    await page.getByRole("button", { name: "New series" }).click();
    const create = page.getByRole("dialog");
    await create.getByRole("button", { name: "Create" }).click();
    await expect(create.getByText("This field is required.")).toBeVisible();
    await create.getByRole("textbox", { name: "Title", exact: true }).fill("Till basics");
    await create.getByLabel("Arabic title").fill("أساسيات الصندوق");
    await create.getByRole("button", { name: "Create" }).click();
    await expect(page).toHaveURL(/\/series\/[0-9a-f-]+$/, { timeout: 30_000 });
    await expect(page.getByRole("heading", { name: "Till basics" })).toBeVisible();
    await expect(page.getByTestId("series-status")).toContainText("Draft");

    // One published reel and one still in review: not enough to publish.
    await page.getByRole("button", { name: "Add reels" }).click();
    const picker = page.getByRole("dialog");
    await picker.getByLabel(/Say the customer's name twice/).check();
    await picker.getByLabel(/Greet within ten seconds/).check();
    await picker.getByRole("button", { name: "Add 2 reels" }).click();
    const list = page.getByTestId("series-reels");
    await expect(list.getByRole("listitem")).toHaveCount(2);
    await expect(page.getByTestId("series-publish-hint")).toContainText("This series has 1");
    await page.getByRole("button", { name: "Publish series" }).click();
    await expect(page.getByText("a series needs at least two published reels before it can be published")).toBeVisible();
    await expect(page.getByTestId("series-status")).toContainText("Draft");

    // Add a second published reel and move it to the top.
    await page.getByRole("button", { name: "Add reels" }).click();
    await page.getByRole("dialog").getByLabel("Search reels").fill("spill");
    await page.getByRole("dialog").getByLabel(/Spill on the floor/).check();
    await page.getByRole("dialog").getByRole("button", { name: "Add 1 reel" }).click();
    await expect(list.getByRole("listitem")).toHaveCount(3);
    await page.getByRole("button", { name: 'Move "Spill on the floor: cone first, mop second" up' }).click();
    await page.getByRole("button", { name: 'Move "Spill on the floor: cone first, mop second" up' }).click();
    await expect(list.getByRole("listitem").first()).toContainText("Spill on the floor");
    await expect(page.getByRole("button", { name: 'Move "Spill on the floor: cone first, mop second" up' })).toBeDisabled();

    await page.getByRole("button", { name: "Publish series" }).click();
    await expect(page.getByText("Series published")).toBeVisible();
    await expect(page.getByTestId("series-status")).toContainText("Published");
    await expect(page.getByTestId("series-status")).toContainText("3 reels, 2 published");

    // A published series cannot drop below two published reels.
    await page.getByRole("button", { name: 'Remove "Spill on the floor: cone first, mop second" from the series' }).click();
    await expect(page.getByText("a published series needs at least two published reels; unpublish it first")).toBeVisible();
    await expect(list.getByRole("listitem")).toHaveCount(3);

    // Rename, and the order survives a reload.
    await page.getByRole("textbox", { name: "Title", exact: true }).fill("Till basics for new staff");
    await page.getByRole("button", { name: "Save", exact: true }).click();
    await expect(page.getByText("Series saved")).toBeVisible();
    await page.reload();
    await expect(page.getByRole("heading", { name: "Till basics for new staff" })).toBeVisible();
    await expect(page.getByTestId("series-reels").getByRole("listitem").first()).toContainText("Spill on the floor");

    // Back to draft, then delete with a confirmation; the reels stay in the library.
    await page.getByRole("button", { name: "Unpublish" }).click();
    await expect(page.getByTestId("series-status")).toContainText("Draft");
    await page.getByRole("button", { name: "Delete", exact: true }).click();
    await expect(page.getByRole("dialog")).toContainText("Its reels stay in the library.");
    await page.getByRole("dialog").getByRole("button", { name: "Delete series" }).click();
    await expect(page).toHaveURL(/\/series$/, { timeout: 30_000 });
    await expect(page.getByRole("row", { name: /Till basics/ })).toHaveCount(0);
    await expect(page.getByRole("row", { name: /First week in the store/ })).toBeVisible();
  });
});

test.describe("topic packs", () => {
  test("a company installs a pack and its reels arrive in review", async ({ page }) => {
    await resetMockDb(page);
    await signIn(page, DEMO.admin);
    await page.getByRole("link", { name: "Topic packs", exact: true }).click();
    await expect(page.getByRole("heading", { name: "Topic packs", exact: true })).toBeVisible();

    const card = page.getByTestId("pack-retail-essentials");
    await expect(card).toContainText("Retail essentials");
    await expect(card).toContainText("2 topics · 5 reels");
    await expect(card).toContainText("Arabic");
    // A draft pack is not on offer.
    await expect(page.getByTestId("pack-food-safety-basics")).toHaveCount(0);

    await card.getByRole("button", { name: "Install" }).click();
    const dialog = page.getByRole("dialog");
    await expect(dialog).toContainText("The reels arrive in review.");
    await expect(dialog).toContainText("approve each one before anyone sees it");
    await dialog.getByRole("button", { name: "Install pack" }).click();

    await expect(card.getByRole("status")).toHaveText("Added 2 topics, 5 reels and 1 series. The reels are waiting in review.");
    await expect(card).toContainText("Installed on");
    await expect(card.getByRole("button", { name: "Install" })).toHaveCount(0);

    // The reels wait for this company's own approvals.
    await page.goto("/library?status=in_review");
    await expect(page.getByRole("link", { name: "Say the total, then the change" })).toBeVisible();
    await expect(page.getByRole("row", { name: /The price on the shelf is lower/ })).toContainText("Decision");
    await page.goto("/series");
    await expect(page.getByRole("row", { name: /Your first day on the shop floor/ })).toContainText("Draft");

    // Still installed after a reload.
    await page.goto("/packs");
    await expect(page.getByTestId("pack-retail-essentials")).toContainText("Installed on");
  });

  test("the operator creates, publishes and grants a pack, and cannot delete an installed one", async ({ page }) => {
    await resetMockDb(page);
    await signIn(page, DEMO.admin);
    await page.goto("/platform");
    await page.getByRole("tab", { name: "Topic packs" }).click();

    const retail = page.getByTestId("platform-pack-retail-essentials");
    await expect(retail).toContainText("Published");
    await expect(retail.getByRole("switch", { name: 'Open "Retail essentials" to every company' })).toHaveAttribute("aria-checked", "true");

    // Installed packs cannot be deleted; the server says what to do instead.
    await retail.getByRole("button", { name: "Delete" }).click();
    await page.getByRole("dialog").getByRole("button", { name: "Delete pack" }).click();
    await expect(page.getByRole("dialog")).toContainText("a company has installed this pack; retire it instead of deleting it");
    await page.getByRole("dialog").getByRole("button", { name: "Keep it" }).click();

    // Create from this company's own topics.
    await page.getByRole("button", { name: "New pack" }).click();
    const create = page.getByRole("dialog");
    await expect(create).toContainText("Recordings of the company's own people");
    await create.getByRole("button", { name: "Create" }).click();
    await expect(create.getByText("Choose at least one topic.")).toBeVisible();
    await create.getByLabel("Pack name").fill("AML starter");
    await create.getByLabel("Arabic name").fill("أساسيات مكافحة غسل الأموال");
    await create.getByLabel(/^AML/).check();
    await create.getByRole("button", { name: "Create" }).click();
    await expect(page.getByText("Pack created as a draft")).toBeVisible();

    const pack = page.getByTestId("platform-pack-aml-starter");
    await expect(pack).toContainText("Draft");
    await expect(pack).toContainText("1 topic · 1 reel");
    await pack.getByRole("button", { name: "Publish" }).click();
    await expect(pack).toContainText("Published");

    // Choose which companies may install it.
    await pack.getByRole("button", { name: "Companies" }).click();
    const grants = page.getByRole("dialog");
    await grants.getByLabel(/Nakheel Clinics/).check();
    await grants.getByRole("button", { name: "Save" }).click();
    await expect(page.getByText("Companies saved")).toBeVisible();
    await expect(pack.getByRole("cell").nth(3)).toHaveText("1");

    // Open to all instead.
    await pack.getByRole("switch", { name: 'Open "AML starter" to every company' }).click();
    await expect(pack.getByRole("cell").nth(3)).toHaveText("All");
    await expect(pack.getByRole("button", { name: "Companies" })).toBeDisabled();

    // Retire, then delete a pack nobody installed.
    await pack.getByRole("button", { name: "Retire" }).click();
    await expect(pack).toContainText("Retired");
    await pack.getByRole("button", { name: "Delete" }).click();
    await page.getByRole("dialog").getByRole("button", { name: "Delete pack" }).click();
    await expect(page.getByText("Pack deleted")).toBeVisible();
    await expect(page.getByTestId("platform-pack-aml-starter")).toHaveCount(0);
  });
});
