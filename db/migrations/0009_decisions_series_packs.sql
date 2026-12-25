-- Decision reels, series, ready-made topic packs (docs/research/smartheads-bundle-features.md).

-- ---------------------------------------------------------------- decision reels
-- A decision reel stops at a hard moment and asks "what would you do?". Its question's options
-- carry a consequence, a grade (best | acceptable | poor) and optional decision-style traits in
-- the same jsonb: [{"key":"A","text":"…","consequence":"…","grade":"best","traits":["cautious"]}].
-- `correct_key` is the best option; `explanation` is what the company's policy says.
ALTER TABLE reels ADD COLUMN format text NOT NULL DEFAULT 'lesson' CHECK (format IN ('lesson', 'decision'));
-- The clip shown after the choice: the right way to handle the moment.
ALTER TABLE reels ADD COLUMN outcome_script text;
ALTER TABLE reels ADD COLUMN outcome_video_key text;
ALTER TABLE reels ADD COLUMN outcome_duration_ms integer CHECK (outcome_duration_ms IS NULL OR outcome_duration_ms BETWEEN 1000 AND 120000);

-- "62 % of colleagues chose this" counts first answers per question.
CREATE INDEX answers_first_choice_idx ON answers (tenant_id, reel_id, chosen_key) WHERE attempt_no = 1;

-- ---------------------------------------------------------------- series
CREATE TABLE series (
  id          uuid PRIMARY KEY DEFAULT uuid_generate_v7(),
  tenant_id   uuid NOT NULL REFERENCES tenants(id),
  title       text NOT NULL CHECK (char_length(title) BETWEEN 1 AND 120),
  title_ar    text,
  description text,
  status      text NOT NULL DEFAULT 'draft' CHECK (status IN ('draft', 'published', 'archived')),
  created_by  uuid REFERENCES users(id) ON DELETE SET NULL,
  created_at  timestamptz NOT NULL DEFAULT now(),
  updated_at  timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX series_tenant_idx ON series (tenant_id, status, created_at DESC);
CREATE TRIGGER series_updated BEFORE UPDATE ON series FOR EACH ROW EXECUTE FUNCTION set_updated_at();

CREATE TABLE series_reels (
  series_id uuid NOT NULL REFERENCES series(id) ON DELETE CASCADE,
  reel_id   uuid NOT NULL REFERENCES reels(id) ON DELETE CASCADE,
  tenant_id uuid NOT NULL REFERENCES tenants(id),
  position  smallint NOT NULL CHECK (position >= 0),
  PRIMARY KEY (series_id, reel_id),
  UNIQUE (series_id, position)
);
CREATE INDEX series_reels_reel_idx ON series_reels (reel_id);

-- ---------------------------------------------------------------- topic packs
-- Ready-made content the platform operator publishes and a company installs. `payload` is a
-- snapshot: {"topics":[{"name","name_ar","description","compliance_tag","is_mandatory",
-- "reels":[{…reel fields, media keys, "tags", "difficulty", "questions":[…]}]}],
-- "series":[{"title","title_ar","description","reels":[[topic index, reel index]]}]}.
CREATE TABLE content_packs (
  id          uuid PRIMARY KEY DEFAULT uuid_generate_v7(),
  slug        text NOT NULL UNIQUE CHECK (slug ~ '^[a-z0-9][a-z0-9-]{1,62}$'),
  name        text NOT NULL,
  name_ar     text,
  description text,
  languages   text[] NOT NULL DEFAULT '{}',
  topic_count integer NOT NULL DEFAULT 0,
  reel_count  integer NOT NULL DEFAULT 0,
  payload     jsonb NOT NULL,
  status      text NOT NULL DEFAULT 'draft' CHECK (status IN ('draft', 'published', 'retired')),
  -- Every company may install it; otherwise only companies with a grant.
  open_to_all boolean NOT NULL DEFAULT false,
  created_at  timestamptz NOT NULL DEFAULT now(),
  updated_at  timestamptz NOT NULL DEFAULT now()
);
CREATE TRIGGER content_packs_updated BEFORE UPDATE ON content_packs FOR EACH ROW EXECUTE FUNCTION set_updated_at();

CREATE TABLE content_pack_grants (
  pack_id    uuid NOT NULL REFERENCES content_packs(id) ON DELETE CASCADE,
  tenant_id  uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
  granted_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (pack_id, tenant_id)
);

CREATE TABLE content_pack_installs (
  tenant_id    uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
  pack_id      uuid NOT NULL REFERENCES content_packs(id),
  installed_by uuid REFERENCES users(id) ON DELETE SET NULL,
  installed_at timestamptz NOT NULL DEFAULT now(),
  topic_count  integer NOT NULL DEFAULT 0,
  reel_count   integer NOT NULL DEFAULT 0,
  PRIMARY KEY (tenant_id, pack_id)
);

-- ---------------------------------------------------------------- row-level security
DO $$
DECLARE t text;
BEGIN
  FOREACH t IN ARRAY ARRAY['series','series_reels','content_pack_grants','content_pack_installs'] LOOP
    EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', t);
    EXECUTE format('ALTER TABLE %I FORCE ROW LEVEL SECURITY', t);
    EXECUTE format(
      'CREATE POLICY %I ON %I USING (tenant_id = current_setting(''app.tenant_id'', true)::uuid) WITH CHECK (tenant_id = current_setting(''app.tenant_id'', true)::uuid)',
      t || '_tenant_isolation', t);
  END LOOP;
END $$;

GRANT SELECT, INSERT, UPDATE, DELETE ON ALL TABLES IN SCHEMA public TO reelearn_admin;
GRANT SELECT, INSERT, UPDATE, DELETE ON series, series_reels, content_pack_installs TO reelearn_app;
-- A company reads the catalogue and its own grants; only the platform operator writes them.
REVOKE ALL ON content_packs, content_pack_grants FROM reelearn_app;
GRANT SELECT ON content_packs, content_pack_grants TO reelearn_app;
-- 0005 keeps these two away from the app role; the blanket grant above must not reopen them.
REVOKE ALL ON platform_operators, platform_integrations FROM reelearn_app;
