-- Preserve the owner, version, operation and accounting of every existing
-- private resource. The new categories have independent desktop consent.
ALTER TABLE campaign_resources
    DROP CONSTRAINT campaign_resources_kind_check,
    ADD CONSTRAINT campaign_resources_kind_check CHECK (kind IN (
        'roster','actors','chapters','references','foundry',
        'identities','vocabulary','attribution'
    ));
