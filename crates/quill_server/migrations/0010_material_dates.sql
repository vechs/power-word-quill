-- Preserve unknown publication times on existing rows until their next edit.
ALTER TABLE materials ADD COLUMN changed_at timestamptz;
CREATE FUNCTION stamp_material_revision() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    NEW.changed_at = clock_timestamp();
    RETURN NEW;
END
$$;
CREATE TRIGGER material_revision_time BEFORE INSERT OR UPDATE ON materials
    FOR EACH ROW EXECUTE FUNCTION stamp_material_revision();
