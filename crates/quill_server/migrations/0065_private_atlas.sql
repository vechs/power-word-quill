-- Annotations on the owner's private copies, never a grant to a material.
ALTER TABLE campaign_preferences DROP CONSTRAINT campaign_preferences_kind_check,
 ADD CONSTRAINT campaign_preferences_kind_check CHECK (kind IN ('views','searches','vocabulary','pins','atlas'));
