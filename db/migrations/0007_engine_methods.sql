-- Learning engine, second round: item-to-item similarity, trending, a per-person best hour
-- for reminders, and a one-question usefulness survey. Per-person learning profiles are
-- computed from the existing event log on request and need no table of their own.

-- "People who finished this also finished that": cosine similarity of the sets of people who
-- finished, saved or shared two reels, shrunk toward zero when few people did both
-- (co / (co + 5)) and kept only from three people up. Rebuilt hourly from the last 90 days.
CREATE TABLE reel_similarity (
  tenant_id    uuid NOT NULL REFERENCES tenants(id),
  reel_id      uuid NOT NULL REFERENCES reels(id) ON DELETE CASCADE,
  other_id     uuid NOT NULL REFERENCES reels(id) ON DELETE CASCADE,
  score        real NOT NULL CHECK (score >= 0 AND score <= 1),
  co_learners  integer NOT NULL,
  refreshed_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (tenant_id, reel_id, other_id)
);
CREATE INDEX reel_similarity_other_idx ON reel_similarity (tenant_id, other_id);

-- 0..1: how far above its 14-day daily rate a reel's distinct finishers are in the last 24 hours.
ALTER TABLE reel_engagement_stats ADD COLUMN trend real NOT NULL DEFAULT 0;

-- The local hour that starts the person's busiest two-hour stretch (null until ten starts).
ALTER TABLE users ADD COLUMN best_hour smallint CHECK (best_hour IS NULL OR best_hour BETWEEN 0 AND 23);

-- "Was this useful for your work?", asked now and then after a reel (Meta's and YouTube's
-- satisfaction surveys, reduced to one question).
ALTER TYPE engagement_kind_t ADD VALUE IF NOT EXISTS 'useful';
ALTER TYPE engagement_kind_t ADD VALUE IF NOT EXISTS 'not_useful';
ALTER TABLE reel_engagement_stats ADD COLUMN useful integer NOT NULL DEFAULT 0;
ALTER TABLE reel_engagement_stats ADD COLUMN not_useful integer NOT NULL DEFAULT 0;

ALTER TABLE reel_similarity ENABLE ROW LEVEL SECURITY;
ALTER TABLE reel_similarity FORCE ROW LEVEL SECURITY;
CREATE POLICY reel_similarity_tenant_isolation ON reel_similarity
  USING (tenant_id = current_setting('app.tenant_id', true)::uuid)
  WITH CHECK (tenant_id = current_setting('app.tenant_id', true)::uuid);
GRANT SELECT, INSERT, UPDATE, DELETE ON reel_similarity TO reelearn_app, reelearn_admin;
