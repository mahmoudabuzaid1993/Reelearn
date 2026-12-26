-- HR system sync and paid topic packs.

-- ---------------------------------------------------------------- HR system sync
-- A person kept in step with the company's HR system carries where they came from, so a
-- leaver can be deactivated here without touching people the company added by hand.
ALTER TABLE users ADD COLUMN IF NOT EXISTS hris_source text;
ALTER TABLE users ADD COLUMN IF NOT EXISTS hris_id text;
CREATE UNIQUE INDEX IF NOT EXISTS users_tenant_hris_uq ON users (tenant_id, hris_source, hris_id) WHERE hris_id IS NOT NULL;

ALTER TYPE integration_kind_t ADD VALUE IF NOT EXISTS 'payments';

-- ---------------------------------------------------------------- paid topic packs
-- A pack with a price is bought before it can be installed. The price excludes VAT, in the
-- smallest unit of the currency (halalas for SAR). 0 keeps a pack free.
ALTER TABLE content_packs ADD COLUMN IF NOT EXISTS price_halalas integer NOT NULL DEFAULT 0 CHECK (price_halalas >= 0);
ALTER TABLE content_packs ADD COLUMN IF NOT EXISTS currency text NOT NULL DEFAULT 'SAR';

-- One company's purchase of one pack. Paying it grants the pack (content_pack_grants), which
-- is what unlocks the install. Amounts are fixed when the order is made.
CREATE TABLE pack_orders (
  id             uuid PRIMARY KEY DEFAULT uuid_generate_v7(),
  reference      text NOT NULL UNIQUE,
  tenant_id      uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
  pack_id        uuid NOT NULL REFERENCES content_packs(id),
  ordered_by     uuid REFERENCES users(id) ON DELETE SET NULL,
  method         text NOT NULL CHECK (method IN ('online', 'bank_transfer')),
  status         text NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'paid', 'cancelled', 'expired')),
  amount_halalas integer NOT NULL CHECK (amount_halalas > 0),
  vat_halalas    integer NOT NULL CHECK (vat_halalas >= 0),
  total_halalas  integer NOT NULL CHECK (total_halalas > 0),
  currency       text NOT NULL,
  provider       text,          -- 'moyasar' for an online order
  provider_ref   text,          -- the provider's invoice ID
  checkout_url   text,          -- the provider's hosted payment page
  paid_at        timestamptz,
  paid_note      text,          -- how it was settled: the provider's payment ID, or the operator's note
  marked_by      uuid REFERENCES users(id) ON DELETE SET NULL,
  created_at     timestamptz NOT NULL DEFAULT now(),
  updated_at     timestamptz NOT NULL DEFAULT now()
);
CREATE TRIGGER pack_orders_updated BEFORE UPDATE ON pack_orders FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE UNIQUE INDEX pack_orders_one_pending_uq ON pack_orders (tenant_id, pack_id) WHERE status = 'pending';
CREATE INDEX pack_orders_provider_ref_idx ON pack_orders (provider_ref) WHERE provider_ref IS NOT NULL;
CREATE INDEX pack_orders_tenant_idx ON pack_orders (tenant_id, created_at DESC);

ALTER TABLE pack_orders ENABLE ROW LEVEL SECURITY;
ALTER TABLE pack_orders FORCE ROW LEVEL SECURITY;
CREATE POLICY pack_orders_tenant_isolation ON pack_orders
  USING (tenant_id = current_setting('app.tenant_id', true)::uuid)
  WITH CHECK (tenant_id = current_setting('app.tenant_id', true)::uuid);

GRANT SELECT, INSERT, UPDATE, DELETE ON pack_orders TO reelearn_admin;
-- A company places and cancels its own orders; only the platform side marks one paid.
GRANT SELECT, INSERT, UPDATE ON pack_orders TO reelearn_app;
