-- Additive: retain default descriptions and tenant-authored data.
ALTER TABLE flare_dictionaries
    ADD COLUMN description_i18n JSONB NOT NULL DEFAULT '{}'
    CHECK (jsonb_typeof(description_i18n) = 'object');
