use super::*;
use std::time::Duration;
pub async fn tick<R: ExecutionRepository>(repository: &R, registry: &Registry) -> Result<bool> {
    let Some(claim) = repository.claim().await? else {
        return Ok(false);
    };
    let outcome = if let Some(handler) = registry.get(&claim.handler) {
        match tokio::time::timeout(Duration::from_secs(30), handler.execute(&claim)).await {
            Ok(Ok(v)) => Outcome::Success(v),
            Ok(Err(e)) => {
                tracing::warn!(error=%e,run_id=%claim.run_id,"job failed");
                Outcome::Failed
            }
            Err(_) => Outcome::TimedOut,
        }
    } else {
        Outcome::Failed
    };
    repository.finish(&claim, outcome).await?;
    Ok(true)
}
pub async fn run<R: ExecutionRepository>(
    repository: R,
    registry: Registry,
    mut stop: tokio::sync::watch::Receiver<bool>,
) -> Result<()> {
    let mut interval = tokio::time::interval(Duration::from_secs(1));
    loop {
        tokio::select! {_=stop.changed()=>break,_=interval.tick()=>{if let Err(e)=tick(&repository,&registry).await{tracing::error!(error=%e,"scheduler tick failed");}}}
    }
    Ok(())
}
