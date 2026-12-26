# Reel formats, series, packs and decision styles

Five things sit on top of the plain "reel, then one question" lesson. Research and reasoning: [research/smartheads-bundle-features.md](research/smartheads-bundle-features.md). Migration: `db/migrations/0009_decisions_series_packs.sql`.

## 1. Decision reels

A reel has a `format`: `lesson` (default) or `decision`. A decision reel is a scene that stops at a hard moment; the question is the decision.

| Step | What the person sees | Where it lives |
|---|---|---|
| Scene | A 20–30 second clip that stops at the moment of decision | `reels.script`, `reels.video_key` |
| Choice | Three options, text only | `questions.options[].text` |
| Consequence | What happens next after *their* option, with a gentle grade | `options[].consequence`, `options[].grade` (`best`, `acceptable`, `poor`) |
| Policy | What the company's policy says | `questions.explanation` |
| Done well | An optional second clip of the best option | `reels.outcome_script`, `reels.outcome_video_key` |

Rules the server enforces:

- Every option of a decision reel needs a consequence. The correct option is always graded `best`; no other option can be; an ungraded option is `poor`.
- The phone never receives consequences, grades or traits before the choice, and after it only the chosen option's consequence. Traits are never sent to the phone.
- Spaced review works unchanged: choosing the best option counts as a correct answer.
- Changing the outcome script drops the rendered outcome clip; regenerating the visual renders it again.

Generation: the script writer is told to stop the scene before the answer, then `write_decision` drafts the options, consequences, grades, traits, the policy line and the outcome script **from the company's own source text**; the render step renders the scene, then the outcome clip. A decision reel therefore costs two renders (the quote shows it) and takes about two more minutes. Translations translate the consequences and keep the master's grades and traits.

Known limits: the outcome clip is rendered in the reel's main language only (other languages see the main-language clip), and it has no separate voice track or captions file.

## 2. How colleagues chose

After answering, the phone can show what share of colleagues chose each option on their first try ("62% of colleagues chose this"). The server sends it only:

- after the person's own answer, never before;
- when at least **10** people in the company have answered that reel;
- when the company's **colleague activity** setting (`social_proof`) is on;
- as percentages that add up to 100, with no names or counts.

It works for lessons and decisions alike.

## 3. Series

An ordered set of 2 to 30 reels, such as "First week in the store". Admins build one under **Series**; it can be published once it holds two published reels, and a published series cannot drop below two.

For the learner a series has a progress bar, a next reel and an end: once every reel is finished there is no next reel. "Finished" means the reel was watched to the end or its question was answered. Reels the person may not see (limited to another group) are left out of their count.

A published series makes its reels playable for everyone who may see them, and once someone has started a series its next reel is brought to the front of practice (reason `series`); only a reel a colleague sent goes before it. This holds with personalisation off too, since it follows from what the person chose to start, not from inferred interest.

## 4. Topic packs

Ready-made content a company installs on top of its own.

- **Making one** (platform operators, **Platform → Topic packs**): a snapshot of chosen topics of one company: its published reels with their questions in every language, dubbed variants, tags and difficulty, and any published series that lies fully inside the snapshot. Recordings of the company's own people (`sme_recorded`) are left out: their consent was given to their employer.
- **Offering it**: a pack is a draft until published; then it is offered to the companies it is granted to, or to all when marked open to all. A retired pack is no longer offered. A pack some company installed cannot be deleted.
- **Installing it** (company admins, **Packs**): once per company. Topics are created under free slugs and are never mandatory; reels arrive **in review**, so the company's L&D and subject expert approve each one before anyone sees it; series arrive as drafts. The install is in the audit log.

Known limits: media files are referenced, not copied, so a pack's videos live in the source company's storage prefix and must not be deleted there; a pack is a snapshot and does not update companies that already installed it; see "Paid packs" below for pricing.

### Paid packs

Migration: `db/migrations/0011_hris_billing.sql`. Payment settings: `docs/ai-providers.md`.

- **Pricing** (platform operators): a pack has a price before VAT in SAR (stored in halalas); 0 keeps it free. A priced pack that is open to all is offered to every company for sale. Granting a company a pack by hand still works and costs it nothing.
- **Buying** (company admins, **Packs**): the pack shows its price, VAT and total. The admin orders it by card, when the platform has a Moyasar key, or by bank transfer. One unpaid order per pack is open at a time; ordering again replaces it.
- **Card**: the admin is sent to Moyasar's payment page and comes back to the console, which asks the API to check the order. The API reads the invoice back from Moyasar; only "paid, in full, in the right currency" settles it.
- **Bank transfer**: the order shows a reference (`RL-…`) and the transfer details. A platform operator marks it paid under **Platform → Topic packs → Orders**, with a note.
- **Paid** means the company is granted the pack; it can then install it as before. Installing a priced pack without a grant answers 402.
- Orders and settlements are in the audit log (`pack.order`, `pack.order_paid`).

Known limits: there are no refunds, discounts, subscriptions or per-seat prices; a paid invoice whose amount does not match its order is logged for a person to look at and grants nothing; the order is a payment request, not a ZATCA tax invoice.

## 5. Decision styles

How a person tends to choose in decision reels, on six axes: by the book ↔ flexible, cautious ↔ bold, thorough ↔ fast, consults ↔ independent, diplomatic ↔ direct, company first ↔ customer first. Each option of a decision reel can carry up to two of these traits; they say how the option decides, never whether it is right.

- An axis appears after **4** first-try choices that carry it; a headline style after **8** decisions and a lean of at least 65% on some axis.
- The person always sees their own, in the app under **Your learning profile**, with a line saying whether their company can see it.
- The company sees it only when learning profiles are on **and** the separate **Decision styles** switch is on. Switching it on needs the admin to confirm employees were told, and is in the audit log. Switching profiles off switches it off, and it does not come back by itself.
- Anyone who switched personalisation off has no decision style, for themselves or the company.
- Admins only, never managers; every profile view is audited.

It describes choices in training scenarios. It is not a rating and must not be used for appraisals, pay, hiring or assigning work: using it that way would put the product in the EU AI Act's high-risk category for employment, and a lawyer should confirm the legal basis under Saudi PDPL before a customer switches it on. People who know they are being profiled may also start choosing the "safe" option, which makes the picture less true over time.

## Tests

- `api/crates/domain/src/decision.rs`: style thresholds, share rounding and the ten-person floor.
- `api/crates/api/tests/formats.rs`: what the phone may see before and after a choice, the editor's rules, the doubled quote, shares, series from draft to end, packs from grant to install, decision-style visibility and opt-out, the demo content.
- `api/crates/worker/src/providers/mod.rs` and `api/crates/worker/tests/pipeline.rs`: a model's decision is checked and normalised, translations keep grades, and a decision job renders two clips.
