-- Push notifications through Firebase Cloud Messaging: one key for the whole platform (the
-- phone app belongs to one Firebase project), set on the Platform page or in the server
-- environment. Each device keeps the token its app registered.
ALTER TYPE integration_kind_t ADD VALUE IF NOT EXISTS 'push';

ALTER TABLE devices ADD COLUMN IF NOT EXISTS push_token_at timestamptz;
CREATE INDEX IF NOT EXISTS devices_push_token_idx ON devices (push_token) WHERE push_token IS NOT NULL;
