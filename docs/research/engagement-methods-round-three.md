# Engagement methods, round three

December 2026. Four research threads: engineering blogs, scientific papers, open-source code, and the behavioural science and law of habit-forming design. The question was which published methods Reelearn's engine still lacked, and which are worth having for a company of 50 to 5,000 people.

No search covers every blog and paper. Many papers were read as abstracts, and platform results are the platforms' own, unreplicated. Nothing below has been measured on Reelearn's users.

## What was missing and is now built

| Method | Evidence | In the engine |
|---|---|---|
| Choose reviews by predicted forgetting | Randomised trial, 11,481 learners analysed: forgetting 40 % lower than easiest-first ([arXiv 2010.04430](https://arxiv.org/abs/2010.04430)) | Practice draws reviews with weight 1 − predicted recall. The daily set asks the likeliest-forgotten due review first. Admins can switch it off |
| A realistic forgetting curve | FSRS defaults predict better than SM-2 for 98 % of 9,999 Anki users (our averaging of the [published results](https://github.com/open-spaced-repetition/srs-benchmark)) | FSRS-6 curve, used only to order reviews. The 1/3/10/30-day schedule is unchanged |
| A difficulty band instead of one point | In a trial with about 37,000 learners, more returned at 35 % errors than at 5 % ([Masaryk University](https://www.fi.muni.cz/reports/files/2016/FIMU-RS-2016-02.pdf)); children doing arithmetic showed the opposite | 70 to 85 % right, corrected for guessing. Both edges are admin settings; the edges are our choice |
| Elo ratings for questions and people | The plain answer rate is biased once an engine chooses who sees what ([Pelánek 2016](https://www.fi.muni.cz/~xpelanek/publications/CAE-elo.pdf)) | Two ratings, moved only by a person's first answer to a question |
| Half-hearted watching as a mild negative | Online test, 80,000 people an arm: next-day return +0.15 to +0.67 % ([arXiv 2412.09950](https://arxiv.org/abs/2412.09950)) | New `partial` signal, −0.2, only below the person's own usual share |
| Re-ranking on the phone | Kuaishou re-ranks loaded videos on the device ([arXiv 2208.09577](https://arxiv.org/abs/2208.09577)) | After a quick skip in practice, loaded reels of that topic move back. Never for someone who switched personalisation off |
| Rotating reminder wording | [Duolingo, KDD 2020](https://research.duolingo.com/papers/yancey.kdd20.pdf) | Six lines in English, Arabic and Urdu, longest-unseen first; several WhatsApp templates can rotate |
| Welcome back after a break | Best of 53 programmes, 61,293 gym members, +27 % visits ([Nature 2021](https://doi.org/10.1038/s41586-021-04128-4)). That programme paid tiny rewards; ours is words only, so expect less | One line after seven days away |

The work also exposed a bug: a reel that never loaded was logged as a quick skip and lowered interest in its topic. The phone now reports a skip only for a reel that started within two seconds and was left going forward.

## Worth building next

1. **Log the probability of each pick.** Without it, ranking changes cannot be evaluated from past data.
2. **Prayer-aware and Ramadan reminder schedule.** Saudi law caps Ramadan days at six hours for Muslim staff and protects rest and prayer breaks. Apply it by company or location; never store who prays or fasts.
3. **Small task goals with visible progress.** 138 randomised studies, d = 0.40 ([Harkin et al.](https://doi.org/10.1037/bul0000025)).
4. **Fade "not for me" more slowly**, and correct for people who save or skip everything.
5. **Full FSRS scheduling**, after a period in shadow.
6. **Team goals and opt-in contests**, short and refreshed. The effect fades and ranking people carries risk.

## Left out on purpose

| Method | Why |
|---|---|
| Random or lottery rewards | No proven gain, clear reputational cost |
| Reading emotion or attention | Banned at work by the EU AI Act |
| More reminders | More opens now, more uninstalls later (17,500 users) |
| Permanent individual leaderboards | Weak evidence, and becomes performance monitoring |
| Rewarding time in the app | Pushes minutes, not learning |
| Reinforcement learning, deep knowledge tracing, learned weights | Need far more data than one company produces |

## How much can be measured

A 50/50 test detects a difference of about 39 points with 50 people, 12 with 500 and 4 with 5,000 (our calculation: 60 % baseline, 80 % power). Published gains are mostly under one point. Do not promise customers those figures; pooling companies is the only route to small effects and needs a legal check.

## Law

On 17 December 2026 the European Commission [fined TikTok €1.91 billion](https://digital-strategy.ec.europa.eu/en/news/commission-fines-tiktok-eur191-billion-breaching-digital-services-act) under the Digital Services Act, naming infinite scroll, autoplay, short videos and highly personalised feeds. That duty covers very large public platforms, not a workplace app. The **Maximum** preset resembled the design that was fined, so it now stops at 90 minutes a day and offers a pause every 30 minutes (our choice of numbers). The nearer risk is working time: pressured practice outside hours may count as work. A lawyer should confirm both.

## Licences

Formulas were reimplemented from descriptions; no code was copied. X's 2023 code, Mastodon, Lemmy and Anki are AGPL: ideas only.

## Corrections to the earlier reports

- X published newer weights in 2026 ([xai-org/x-algorithm](https://github.com/xai-org/x-algorithm)); the 2023 weights are out of date.
- FRec (usage +0.300 %) and CWM (watch time +2.9 %) do have online results.
- The "85 % rule" was derived for two-choice classification, not workplace questions.
- Bayesian knowledge tracing and half-life regression are no longer recommended.
