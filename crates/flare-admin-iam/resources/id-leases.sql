-- Fresh Platform target; upper 512 node identities are disjoint from IM Server.
CREATE TABLE IF NOT EXISTS platform_iam.id_leases (
 slot SMALLINT PRIMARY KEY CHECK(slot BETWEEN 512 AND 1023), owner UUID, until_ms BIGINT NOT NULL DEFAULT 0 CHECK(until_ms>=0)
);
INSERT INTO platform_iam.id_leases(slot) SELECT generate_series(512,1023)::smallint ON CONFLICT (slot) DO NOTHING;
ALTER TABLE platform_iam.id_leases OWNER TO platform_iam_owner;
REVOKE ALL ON platform_iam.id_leases FROM PUBLIC;
GRANT SELECT,UPDATE ON platform_iam.id_leases TO platform_api,platform_worker;
