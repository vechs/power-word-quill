-- One sanitised image per draft. A new review replaces any outstanding
-- transfer. Store only the digest of the short-lived URL's random component.
CREATE TABLE wizard_artwork (
    workspace_id uuid NOT NULL,
    campaign_id uuid NOT NULL,
    id uuid NOT NULL,
    png bytea NOT NULL CHECK (octet_length(png) BETWEEN 1 AND 2097152),
    sha256 text NOT NULL CHECK (sha256 = encode(sha256(png),'hex')),
    transfer bytea UNIQUE CHECK (octet_length(transfer)=32),
    issuer_device uuid REFERENCES devices(id) ON DELETE SET NULL,
    expires timestamptz,
    revision bigint,
    relay_revision bigint,
    PRIMARY KEY (workspace_id,campaign_id,id),
    FOREIGN KEY (workspace_id,campaign_id,id)
      REFERENCES wizard_drafts(workspace_id,campaign_id,id) ON DELETE CASCADE
);
CREATE INDEX wizard_artwork_issuer ON wizard_artwork(issuer_device) WHERE issuer_device IS NOT NULL;

-- Managed servers replace this function through their private migrations.
CREATE FUNCTION public.pwq_wizard_upload_bytes(payer uuid,kind text)
 RETURNS bigint LANGUAGE sql STABLE AS $$
    SELECT CASE kind WHEN 'monster' THEN 52428800 WHEN 'item' THEN 2097152 ELSE 0 END::bigint
$$;
