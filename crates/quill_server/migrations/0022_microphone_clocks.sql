-- Finalized tracks retain their origin after an invitation has been revoked.
-- PCM already contains the offset from this epoch as leading silence.
CREATE TABLE microphone_clocks (
    upload_id uuid PRIMARY KEY REFERENCES audio_uploads(id) ON DELETE CASCADE,
    room uuid NOT NULL,
    opened_ms bigint NOT NULL
);

CREATE FUNCTION pwq_cancel_microphone() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    UPDATE audio_uploads SET retired=true
    WHERE id=OLD.id AND track=OLD.track AND uploader=OLD.participant AND received<size;
    RETURN OLD;
END;
$$;
CREATE TRIGGER cancel_microphone AFTER DELETE ON microphone_takes
FOR EACH ROW EXECUTE FUNCTION pwq_cancel_microphone();
