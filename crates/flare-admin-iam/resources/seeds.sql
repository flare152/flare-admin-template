-- System rows of platform_iam, plus the kernel registry rows of the job handlers IAM owns.

-- Required system rows only. No employee, tenant, application, business
-- subscription, credential or implicit user/role binding.
INSERT INTO platform_iam.id_leases(slot)
 SELECT generate_series(512,1023)::smallint;

-- IAM's platform job handlers (`RoleBundlePublish`, `IamRetention`) and their default jobs,
-- editable through the normal API.
INSERT INTO platform_kernel.job_handlers(handler,platform) VALUES
 ('role_bundle_publish',true),
 ('iam_retention',true);
INSERT INTO platform_kernel.flare_jobs(tenant_id,name,handler,cron,enabled,next_run_at)
 SELECT '*',name,handler,cron,true,public.ms_now()+5000 FROM (VALUES
 ('角色权限包发布','role_bundle_publish','*/5 * * * * *'),
 ('员工会话与登录记录清理','iam_retention','0 30 3 * * *')
 ) AS defaults(name,handler,cron);
