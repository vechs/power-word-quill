-- Optional peak envelope for canonical PCM. Retired with the originating upload.
-- While a sample straddles a chunk boundary its low byte occupies the final slot.
ALTER TABLE audio_uploads ADD COLUMN peak_envelope bytea
    CHECK (octet_length(peak_envelope) IN (1024, 1025));
