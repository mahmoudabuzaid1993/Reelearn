# The learning engine

The engine decides which reel each person sees next, how long practice can run, and when to remind people. It follows the published structure of short-video recommenders (Meta Reels, TikTok, YouTube, Kuaishou). Its value model rewards learning as well as attention. Each company tunes how hard it pushes, from **Gentle** to **Maximum**.

The research behind it, with a label on every number (official, paper, reported or our choice), is in [research/short-video-recommenders.md](research/short-video-recommenders.md).

## 1. The pipeline

| Stage | Large platforms | Reelearn |
|---|---|---|
| Event logging | Every impression, view, skip, like, share, "not interested" | `engagement_events`, partitioned by month; counters in `reel_engagement_stats` updated in the same transaction |
| Retrieval | Several candidate sources mixed (two-tower nearest neighbours, follows, trends) | One SQL query per request. Candidates are the reels assigned to the person, the open catalogue when the company allows it, reels a colleague sent, and due reviews. A company catalogue is hundreds to a few thousand reels, so nothing needs an approximate index |
| Early ranking | A light model distilled from the late ranker | Not needed at this size |
| Late ranking | A multi-task network; predictions combined in a weighted sum, negatives subtracted | Smoothed predictions per signal, combined by the value model below, with weights the company sets |
| Re-ranking | Integrity, diversity, exploration | Only approved, published reels. Colleague shares lead, the run of one topic is capped, a share of slots explores under-seen reels, reviews are interleaved |

Code: pure ranking in `api/crates/domain/src/engine/`, loading in `api/crates/db/src/engine.rs` and `repos/engine.rs`, HTTP in `api/crates/api/src/services/engine.rs` and `routes/engine.rs`, upkeep in `api/crates/worker/src/jobs/engine.rs`.

## 2. Signals

| Signal | Source | Interest change (topic; tags get half) |
|---|---|---|
| impression | the ranker, with score and reason | 0 |
| start | `/me/watch` with 0 ms, or `/me/events` | +0.05 |
| skip (left before 3 s) | `/me/events`, or a short `/me/watch` | −0.6 |
| partial (left between 3 s and 90 %) | `/me/events` | −0.2, only when the person stayed for less than their own usual share (from ten watches); not used within the session |
| complete (past 90 %) | `/me/watch` | +1 |
| rewatch | `/me/events` | +1.5 |
| save / unsave | `/me/saved/{id}` | +2 / −1 |
| share | `/me/shares` | +3 |
| not_relevant ("not for me") | `/me/events` | −4 |
| more_like_this | `/me/events` | +3 |
| correct / wrong answer | `/me/answers` | +0.4 / +0.15 |

The phone reports a skip or a partial watch only for a reel that started playing within two seconds, was left going forward, and was not finished before. A reel that failed to load says nothing about interest.

Interest is a time-decayed sum that is **not normalised**, so ten completions count ten times. This follows Meta's note on HSTU that the intensity of a preference is itself a signal. Each event decays the stored score to now, then adds:

```text
score(now) = clamp(score(t) · 0.5^((now − t) / half_life) + Δ, −20, 50)
```

Readers decay to the current time the same way. The half-life is a company setting, 14 days by default.

## 3. Predictions and the value model

Each prediction is a smoothed rate, pulled toward a prior until there is evidence (`(k + prior·m) / (n + m)`), then moved by the person's interest:

- **P(complete)** is the reel's completion rate, smoothed toward the company's rate for reels **of the same length band**. The value model uses the *lift*, P(complete) divided by the band rate, so a 70-second reel finished by 60 % beats a 15-second reel finished by 75 % when their bands average 40 % and 90 %. This is Meta's "watch more than 95 % of users for reels of the same length" and Kuaishou's duration debiasing, reduced to five bands.
- **P(skip under 3 s)**, **P(save)**, **P(share)** and **P(not for me)**. A muted topic makes P(not for me) 1.
- **P(correct)** compares two Elo ratings, the person's ability and the question's difficulty, with a floor for guessing: `g + (1 − g)·σ(ability − difficulty)`, `g = 1 / options`. Only a person's first answer to a question moves the ratings. Before that, difficulty starts from the answer rate so far, pulled toward the studio's rating (1 to 5), and ability from the person's answer rate.

The score:

```text
score = w_completion · lift/2                         (lift capped at 2)
      + w_learning   · max(0, 1 − (distance of P(correct) from the band / 0.3)²)
      + w_save       · min(10·P(save), 1.5)
      + w_share      · min(20·P(share), 1.5)
      + w_interest   · (tanh(interest/5) + 0.5 if followed)
      + w_urgency    · (1 + days-to-deadline boost if mandatory, 0.3 if assigned)
      + w_freshness  · e^(−age/10 days)
      + w_social     · cohort popularity (location, job title, team; 0..1)
      − w_skip       · min(2·P(skip), 2)
      − w_not_relevant · min(10·P(not for me), 3)
      − w_repeat     · [finished before]
      + w_session    · tanh(session interest / 2)   (negative after a skip)
      + w_similar    · similarity to what they recently finished   (0..1)
      + w_format     · length and style fit   (−1..1)
      + w_trending   · trend today   (0..1, with colleague activity on)
      + 3 if a colleague sent it
```

The last four terms were added in the second round (research: [research/reels-engagement-and-learner-profiles.md](research/reels-engagement-and-learner-profiles.md)):

- **This session.** The last ten signals of the practice session, newest first, each worth 0.8 of the one after it, summed per topic with the same deltas as long-term interest. A finish pulls the next reels toward that topic and a quick skip pushes them away, within the same session. This is Kuaishou's real-time re-rank reduced to counters.
- **Also finished.** Item-to-item similarity: for two reels, the cosine of the sets of people who finished, saved or shared them over 90 days, times `co / (co + 5)`, kept from three people up. A candidate's value is its highest similarity to the person's last 20 liked reels. Rebuilt hourly in `reel_similarity`.
- **Length and style fit.** The person's completion rate per length band and per style over their own average, smoothed with five pseudo-starts, from the last 90 days. Shown from ten starts.
- **Trending.** Distinct people finishing a reel in practice in the last 24 hours against its 14-day daily average, from three people up.

These four are personalisation or colleague activity: they are zero for someone who switched personalisation off, and trending is zero when the company switched colleague activity off.

The scale factors put every term on roughly 0 to 1, so the weights read as relative importance. The learning term is full inside a band of answer rates, 70 to 85 % by default, and falls to zero 30 points outside it. The band is set for four options and moved for other counts, so it stands for the same share of people who really know. Its edges are our choice; trials support "neither very easy nor very hard" but publish no optimum.

**Job-title fit.** When role matching is on, TypeSafe Jev's judgement of how relevant a reel is to the person's job title adds up to ±3 interest, fading out over the person's first 25 signals.

## 4. Re-ranking

1. **Colleague shares first.** At most two per batch, then the share is marked opened when the reel starts.
   Next comes the following part of a series the person has started (a fixed boost of 2.0, reason `series`), whether or not they switched personalisation off: they chose to start it. See [formats.md](formats.md).
2. **Exploration.** In each slot, with probability `exploration_rate`, the best reel with fewer than 30 impressions is chosen by an upper-confidence bonus `√(ln N / (n + 1))`. A person with no interest history gets 2.5 times the rate for their first 20 items. The draw is seeded by person, session and position, so a request ranks the same way twice.
3. **Diversity.** No more than `max_same_topic_in_row` reels of one topic in a row. On top of that hard rule, each reel of a topic already in the batch multiplies the next one's score by `topic_fatigue` (0.85 by default; 1 switches it off). Mandatory reels are never discounted.
4. **Reviews.** Every `review_every` reels, a question answered before, after its reel plays again. With `review_by_forgetting` on it is drawn with weight 1 − predicted recall (FSRS-6 curve; nothing above 95 %). Off, it is one the person got wrong or that is due within three days.
5. **Muted topics** are dropped unless mandatory, from the review questions too.

The daily plan uses the same value model to order its new reels after mandatory ones. Its caps are unchanged; with `review_by_forgetting` on, the due review most likely forgotten comes first.

**On the phone.** After a quick skip or "not for me" in practice, loaded reels of that topic move behind the others without waiting for the next batch. Shared, mandatory and review reels stay put. The batch says `adapt_on_device: false` when the person switched personalisation off.

## 5. Practice sessions and the budget

`GET /me/next` opens or resumes a session. Each batch is logged as impressions. The phone reports practice time with `POST /me/events {active_ms}` every 30 seconds while the screen is in front.

Practice closes, with `budget.stop` saying why, when any of these holds:

- the company switched practice off
- the person is paused
- it is outside the delivery windows and the company does not allow practice outside work hours
- the daily or session minutes are spent
- nothing is left to show

With `autoplay_next` on, the stack moves to the next reel by itself after an answer.

The phone shows a pause card every `break_reminder_minutes`. Reels finished in the last three days are left out of practice.

## 6. What a company tunes

Presets are our choices; editing any value makes the settings **Custom**.

| Setting | Gentle | Balanced (default) | Intense | Maximum | Range |
|---|---|---|---|---|---|
| Practice after the minute | off | on | on | on | |
| Practice minutes a day | n/a | 15 | 45 | 90 | 0 to 240 (0 = no cap) |
| Minutes a session | n/a | 10 | 20 | no cap | 0 to 240 |
| Pause suggestion every | n/a | 10 min | 20 min | 30 min | 0 to 120 |
| Practice outside work hours | no | no | yes | yes | |
| Reminders a day | 1 | 1 | 2 | 3 | 0 to 6 |
| Remind after hours away | never | 24 | 8 | 4 | 0 to 72 |
| Exploration | 5 % | 10 % | 12 % | 15 % | 0 to 50 % |
| Interest half-life | 21 d | 14 d | 10 d | 7 d | 1 to 90 |
| Same topic in a row | 1 | 2 | 2 | 3 | 1 to 5 |
| Repeat-topic discount | 0.80 | 0.85 | 0.90 | 0.95 | 0.5 to 1 |
| Review every N reels | never | 4 | 5 | 6 | 0 to 10 |
| Review by predicted forgetting | on | on | on | on | |
| Answer-rate band | 70–85 % | 70–85 % | 70–85 % | 70–85 % | 50 to 95 % |
| Remind at each person's usual time | off | on | on | on | |
| Ask "was this useful?" every N reels | never | 12 | 10 | 8 | 0 to 50 |
| Session / also-finished weight | 0.5 / 0.3 | 1.0 / 0.6 | 1.4 / 0.9 | 1.8 / 1.2 | 0 to 5 |
| Format / trending weight | 0.3 / 0 | 0.5 / 0.4 | 0.7 / 0.7 | 0.9 / 1.0 | 0 to 5 |
| Open catalogue, colleague activity | off | on | on | on | |
| Completion / learning weight | 1.0 / 1.5 | 1.2 / 1.2 | 1.6 / 0.9 | 2.0 / 0.6 | 0 to 5 |
| Share / interest weight | 0.5 / 0.8 | 1.0 / 1.0 | 1.4 / 1.4 | 1.8 / 1.8 | 0 to 5 |

Admins use **Learning engine** in the console, or the API directly:

- `GET /admin/engine` returns the settings and the four presets.
- `PUT /admin/engine {"intensity":"intense"}` switches preset.
- `PUT /admin/engine {"daily_minutes_cap":30,"weights":{"share":2}}` changes fields; the result is re-labelled Custom.

Every change is in the audit log with the before and after values.

A company on a preset follows that preset, including later changes to it. Custom settings stay as saved, and a setting added since then starts from Balanced (`EngineSettings::from_stored`).

## 7. Guardrails that are not tunable

- **"Not for me" and quick skips always count.** Their weights cannot go below 1, because they are the person's own signals.
- **Mandatory topics are never hidden.** Mute is refused for them.
- **Each person can turn personalisation off** (`PUT /me/personalization`). Practice is then ordered without interest, colleague activity or exploration. This follows EU DSA Articles 27 and 38 as best practice.
- **Purpose limitation (Saudi PDPL).** Engagement and interest data choose reels and, when the company switches learning profiles on (section 11), describe learning preferences to its admins. They never appear in readiness, manager views or performance reviews. The personal-data export includes all of it: interest per topic and tag, signal counts, practice sessions and colleague shares.
- **Group thresholds.** Insights leave out locations with fewer than three people practising.
- **Reminders only inside delivery windows**, only for people with reminders on, never more than the company's daily number, and never within the "remind after" interval of the last one.
- **No emotion inference.** The EU AI Act (Article 5(1)(f)) bans inferring emotions at work, and attention monitoring is given as an example. Nothing here reads mood or attention.
- **No variable rewards.** This is Reelearn's own choice. The AI Act does not name them; regulators discuss them as manipulative design.
- **The Maximum preset** had no daily limit and no pause card until December 2026. That was close to what the European Commission objected to against TikTok, which it fined €1.91 billion on 17 December 2026. Those rules bind very large public platforms and do not bind a workplace learning app for adults, but Maximum now stops at 90 minutes a day and offers a pause every 30. It still has no limit on one session, allows practice outside work hours and sends up to three reminders a day. A company can remove the limits only by editing them itself, which makes its settings Custom.

## 8. Insights

`GET /admin/engine/insights?range=30d` reports:

- practice minutes, sessions and reels per session
- completion and quick-skip rates
- saves, "not for me" and sharing, with the opened rate
- daily practice
- interest by topic, with follows and mutes, and by tag
- practice by location
- completion by length band
- why reels were shown
- per-reel performance, to fix or retire weak reels

The survey: after about one reel in `survey_every`, the phone asks "was that reel useful for your work?". The answer is a `useful` or `not_useful` signal (+2 / −2 interest), counted per reel in the insights.

## 9. Upkeep

The scheduler enqueues `engine_hourly` per tenant once an hour. It:

- recomputes the duration-band baselines from the running reel statistics
- rebuilds the 7-day colleague activity table (`cohort_reel_stats`) from the event log
- rebuilds `reel_similarity`, each reel's trend and each person's best hour (the start of their busiest two-hour stretch, from ten starts)
- schedules re-engagement reminders, which `send_delivery` sends like any other reminder. With `smart_send_time` on, a person whose best hour is known is reminded only in that hour or the one before it. Each reminder uses the wording that person saw longest ago (`domain::reminders`, stored in `deliveries.template`), and one welcome-back line after seven days away. When WhatsApp templates are set, the words are the template's; a comma-separated list in `template_reminder` rotates

Partition maintenance covers `engagement_events`.

## 10. Tests

| Where | What |
|---|---|
| `domain::engine` (42 unit tests) | presets and validation, interest decay, duration normalisation, skips, interest and mute, shares first, topic runs, reproducible exploration, the learning term's peak, zero weights, urgency, the budget |
| `api/tests/engine.rs` (11 HTTP tests on Postgres) | practice batches and impressions, the budget closing by settings and by session time, signals moving interest and statistics, follow and mute, sharing and its access rules, admin tuning with validation and audit, insights, personalisation off |
| `web` | settings logic (vitest), and Playwright for switching preset, tuning and saving as Custom, and the insights tab |
| `mobile` | the practice controller (batches, the end card, practice off, pause cards and the session cap, signals), the practice screen (reason line, send to a colleague, "not for me"), "Your topics", "Keep going" |

## 11. Learning profiles

A learning profile says how someone likes to learn. It is for planning content and timing. It is not a performance record, and it must not be used for appraisals, pay, discipline or assigning work: under the EU AI Act that use would make it a high-risk system.

| Line | From | Shown when |
|---|---|---|
| Learning rhythm | active days in the last 28 against the 28 before, days since last active, streak | always (reports already show activity) |
| Likely to drop off | half recency, a quarter the fall in active days, a quarter weak habit; a streak of three lowers it | always, as low, medium or high |
| Interests | the decayed topic and tag interest of section 2; each line marked chosen (follow, mute) or inferred | ten signals |
| Reel length, reel style | completion rate per bucket over the person's own average; a preference needs five starts in the bucket, a lift of 1.15 and a second bucket to compare with | ten signals |
| When they learn | starts per local hour and weekday over 90 days; the daypart and the best hour | ten starts |
| How they use the app | explorer, specialist, finisher, selective, collector, sharer, rewatcher, each with its own threshold | ten starts |
| Where each topic stands | share of questions remembered on a spaced review: starting, building, solid, strong | three questions |
| What the engine would show next | the ranker's top three, without exploration | always |
| How they tend to decide | which traits the options they chose in decision reels carry, on six two-pole axes | four choices on an axis, and only with the company's separate decision-style switch on ([formats.md](formats.md), section 5) |

Rules, in `domain::engine::profile` (pure) and `services::profiles`:

- **Aggregates and bands only.** No individual answers, no timeline of activity, no score to rank people by. Regulators have fined fine-grained monitoring of employees (CNIL v Amazon France Logistique, 2023).
- **Rule-based labels, no clustering.** Published guidance asks for 70 to 100 people per clustering variable, which most companies do not have.
- **Off by default.** `PUT /admin/profiles/settings {"enabled": true, "employees_informed": true}` switches profiles on; the admin must confirm employees were told. The switch and who flipped it are in the audit log.
- **Admins only.** `GET /admin/profiles/{user_id}` answers 403 for managers and when profiles are off. Every view writes `profile.view` to the audit log.
- **The person sees the same thing.** `GET /me/profile` returns the same profile, with `visible_to_company`. The app shows it under Settings → Your learning profile.
- **Opting out empties it.** Someone who turned personalisation off has no interests, preferences, rhythm or traits for anyone to open.
- **Company-wide counts stay available without names.** `GET /admin/profiles` always returns how many people are at each learning rhythm; a level with one or two people shows no number.

The company is the controller and is responsible for its legal basis and its notice to employees: in Saudi Arabia normally a documented legitimate-interest assessment under the PDPL, in the UAE and Qatar consent. See [the research report](research/reels-engagement-and-learner-profiles.md) for the sources and their limits; a lawyer must confirm before a customer relies on it.
