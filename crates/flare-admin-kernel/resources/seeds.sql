-- System rows of platform_kernel only: no employee, tenant or business data.

-- The kernel's own platform handler (`jobs::Heartbeat`) and its default job, editable through
-- the normal API. A host that runs these seeds registers `Heartbeat` in its job registry.
INSERT INTO platform_kernel.job_handlers(handler,platform) VALUES ('system.heartbeat',true);
INSERT INTO platform_kernel.flare_jobs(tenant_id,name,handler,cron,enabled,next_run_at)
 VALUES ('*','系统心跳检查','system.heartbeat','0 */5 * * * *',true,public.ms_now()+5000);
