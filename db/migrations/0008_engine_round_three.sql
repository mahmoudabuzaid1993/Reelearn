-- Learning engine, third round (docs/research/engagement-methods-round-three.md).

-- Which reminder wording was sent, so the next one can be a wording this person has not seen
-- recently (Duolingo's recovering-difference idea, reduced to "longest ago first").
ALTER TABLE deliveries ADD COLUMN template text;

-- Elo ratings from first answers. Proportion correct is a biased difficulty estimate once the
-- engine chooses who sees which question; Elo corrects for who answered.
-- Null until the first answer after this migration: the engine then starts from the answer
-- rate already collected, or from the studio's difficulty.
ALTER TABLE reel_engagement_stats ADD COLUMN elo real;
ALTER TABLE reel_engagement_stats ADD COLUMN elo_answers integer NOT NULL DEFAULT 0;
ALTER TABLE user_stats ADD COLUMN ability real;
ALTER TABLE user_stats ADD COLUMN ability_answers integer NOT NULL DEFAULT 0;

-- Left between three seconds and 90 %: a mild sign, counted against a topic only when the
-- person stayed for less than their own usual share of a reel.
ALTER TYPE engagement_kind_t ADD VALUE IF NOT EXISTS 'partial';
ALTER TABLE reel_engagement_stats ADD COLUMN partials integer NOT NULL DEFAULT 0;
