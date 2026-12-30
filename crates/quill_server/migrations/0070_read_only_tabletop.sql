-- No external credentials or clipboard data. Empty rows remain revision tombstones.
ALTER TABLE campaign_relays ADD COLUMN read_only_provider text NOT NULL DEFAULT ''
    CHECK (read_only_provider = '' OR
          (read_only_provider = 'owlbear' AND relay_url = '' AND world = ''
           AND payer IS NULL AND foundry_origin = '' AND NOT shared));
