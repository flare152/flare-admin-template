INSERT INTO platform_kernel.job_handlers(handler,platform) VALUES ('files.s3_cleanup',true);
INSERT INTO platform_kernel.flare_jobs(tenant_id,name,handler,cron,enabled,next_run_at)
 VALUES ('*','对象清理','files.s3_cleanup','0 * * * * *',true,public.ms_now()+5000);
