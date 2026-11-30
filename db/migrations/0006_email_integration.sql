-- E-mail (SMTP) as an integration: sign-in codes for people who sign in by e-mail, review
-- requests and invites for people without a WhatsApp number. Set per company in Settings, or
-- once for everyone on the Platform page.
ALTER TYPE integration_kind_t ADD VALUE IF NOT EXISTS 'email';
