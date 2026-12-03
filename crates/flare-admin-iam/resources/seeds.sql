-- System rows of platform_iam only: no employee, tenant or business data.

-- Required system rows only. No employee, tenant, application, business
-- subscription, credential or implicit user/role binding.
INSERT INTO platform_iam.id_leases(slot)
 SELECT generate_series(512,1023)::smallint;
