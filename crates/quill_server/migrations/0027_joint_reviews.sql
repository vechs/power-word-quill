-- Optional second attribution for a single, explicitly reviewed publication.
ALTER TABLE material_history ADD COLUMN also_proposed_by uuid REFERENCES users;
