-- Applied to fresh deployments selecting the S3 byte backend.
CREATE TABLE platform_files.s3_objects (
    object_key varchar(1024) PRIMARY KEY,
    tenant_id varchar(20) NOT NULL,
    file_id varchar(20),
    object_version varchar(1024),
    cleanup_after_ms bigint NOT NULL,
    cleanup_claimed boolean NOT NULL DEFAULT false,
    CHECK (file_id IS NULL OR (object_version IS NOT NULL AND NOT cleanup_claimed)),
    UNIQUE (tenant_id, file_id),
    FOREIGN KEY (tenant_id, file_id) REFERENCES platform_files.flare_files(tenant_id, id)
);
CREATE INDEX s3_objects_cleanup ON platform_files.s3_objects (cleanup_after_ms, object_key)
    WHERE file_id IS NULL;
ALTER TABLE platform_files.s3_objects OWNER TO platform_files_owner;
REVOKE ALL ON platform_files.s3_objects FROM PUBLIC;
GRANT SELECT, INSERT ON platform_files.s3_objects TO platform_api;
GRANT UPDATE (file_id, object_version, cleanup_after_ms) ON platform_files.s3_objects TO platform_api;
GRANT SELECT, DELETE ON platform_files.s3_objects TO platform_worker;
GRANT UPDATE (cleanup_after_ms, cleanup_claimed) ON platform_files.s3_objects TO platform_worker;
GRANT SELECT ON platform_files.s3_objects TO platform_reader;
