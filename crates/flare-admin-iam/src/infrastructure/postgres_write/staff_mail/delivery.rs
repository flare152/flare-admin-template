use super::*;
use crate::domain::fingerprint;
use async_trait::async_trait;
use lettre::{
    AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor,
    transport::smtp::authentication::Credentials,
};
use sqlx::Row;
use std::{net::SocketAddr, time::Duration};

#[async_trait]
pub trait MailDelivery: Send + Sync {
    /// Never include recipient/body/provider responses in diagnostics.
    async fn send(&self, to: &str, subject: &str, body: &str, message_id: &str) -> Result<()>;
}
/// The SMTP relay staff mail is delivered through.
pub struct SmtpConfig {
    pub host: String,
    pub port: u16,
    pub from: String,
    /// Username and password, set together or not at all.
    pub credentials: Option<(String, zeroize::Zeroizing<String>)>,
}
pub struct SmtpDelivery {
    transport: AsyncSmtpTransport<Tokio1Executor>,
    from: lettre::message::Mailbox,
}
impl SmtpDelivery {
    /// A STARTTLS relay. The host reads the settings from its own configuration.
    pub fn new(config: SmtpConfig) -> Result<Self> {
        let host = config.host;
        if host.is_empty() || host.len() > 253 || host.chars().any(char::is_control) {
            return Err(Error::Unavailable);
        }
        if config.port == 0 {
            return Err(Error::Unavailable);
        }
        let from = config.from.parse().map_err(|_| Error::Unavailable)?;
        let mut transport = AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&host)
            .map_err(|_| Error::Unavailable)?
            .port(config.port)
            .timeout(Some(Duration::from_secs(10)));
        if let Some((user, password)) = config.credentials {
            if user.is_empty() || password.is_empty() {
                return Err(Error::Unavailable);
            }
            transport = transport.credentials(Credentials::new(user, password.to_string()));
        }
        Ok(Self {
            transport: transport.build(),
            from,
        })
    }
    /// Explicit controlled local receiver only. No DNS/wildcard or external
    /// plaintext SMTP fallback is permitted by this constructor.
    pub fn controlled_loopback(address: SocketAddr, from: &str) -> Result<Self> {
        if !address.ip().is_loopback() || address.port() == 0 {
            return Err(Error::Forbidden);
        }
        Ok(Self {
            transport: AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(
                address.ip().to_string(),
            )
            .port(address.port())
            .timeout(Some(Duration::from_secs(10)))
            .build(),
            from: from.parse().map_err(|_| Error::Unavailable)?,
        })
    }
}
#[async_trait]
impl MailDelivery for SmtpDelivery {
    async fn send(&self, to: &str, subject: &str, body: &str, message_id: &str) -> Result<()> {
        let message = Message::builder()
            .from(self.from.clone())
            .to(to.parse().map_err(|_| Error::Unavailable)?)
            .subject(subject)
            .message_id(Some(format!("<{message_id}@staff.flare.invalid>")))
            .body(body.to_owned())
            .map_err(|_| Error::Unavailable)?;
        self.transport
            .send(message)
            .await
            .map_err(|_| Error::Unavailable)?;
        Ok(())
    }
}
impl StaffMail {
    /// One claimed row, no unbounded spawn or SQL connection held during SMTP.
    pub async fn deliver_one(&self, delivery: &dyn MailDelivery) -> Result<bool> {
        let mut tx = super::owner::transaction(&self.pool).await?;
        sqlx::query("UPDATE platform_iam.staff_mail_outbox SET status='failed',payload=NULL,lease_id=NULL,lease_until=NULL WHERE id IN (SELECT id FROM platform_iam.staff_mail_outbox WHERE status='pending' AND attempts>=10 AND (lease_until IS NULL OR lease_until<=public.ms_now()) ORDER BY id LIMIT 128 FOR UPDATE SKIP LOCKED)")
            .execute(&mut *tx).await.map_err(|_|Error::Unavailable)?;
        sqlx::query("UPDATE platform_iam.staff_mail_outbox o SET status='cancelled',payload=NULL,lease_id=NULL,lease_until=NULL WHERE o.id IN
          (SELECT q.id FROM platform_iam.staff_mail_outbox q JOIN platform_iam.staff_mail_tokens t ON t.id=q.id JOIN platform_iam.flare_iam_employees e ON e.id=t.subject_id
           WHERE q.status='pending' AND (q.expires_at<=public.ms_now() OR t.consumed_at IS NOT NULL OR NOT e.is_active OR e.tenant_id IS DISTINCT FROM t.scope_tenant_id OR e.password_hash IS NULL
             OR (t.purpose='invite' AND COALESCE(e.attrs->'must_change_password','false'::jsonb)<>'true'::jsonb)) ORDER BY q.id LIMIT 128 FOR UPDATE OF q SKIP LOCKED)")
            .execute(&mut *tx).await.map_err(|_|Error::Unavailable)?;
        let row=sqlx::query("SELECT o.*,t.password_fingerprint,t.email_fingerprint,t.purpose,e.password_hash,e.email FROM platform_iam.staff_mail_outbox o JOIN platform_iam.staff_mail_tokens t ON t.id=o.id JOIN platform_iam.flare_iam_employees e ON e.id=t.subject_id
          WHERE o.status='pending' AND o.available_at<=public.ms_now() AND o.expires_at>public.ms_now() AND t.consumed_at IS NULL AND e.is_active
           AND (o.lease_until IS NULL OR o.lease_until<=public.ms_now()) AND o.attempts<10 ORDER BY o.available_at,o.id LIMIT 1 FOR UPDATE OF o SKIP LOCKED")
            .fetch_optional(&mut *tx).await.map_err(|_|Error::Unavailable)?;
        let Some(row) = row else {
            tx.commit().await.map_err(|_| Error::Unavailable)?;
            return Ok(false);
        };
        let id: String = row.get("id");
        let subject: String = row.get("subject_id");
        let valid = row.get::<String, _>("password_fingerprint")
            == fingerprint(&row.get::<String, _>("password_hash"))
            && row.try_get::<String, _>("email").is_ok_and(|email| {
                fingerprint(&email) == row.get::<String, _>("email_fingerprint")
            });
        if !valid {
            sqlx::query("UPDATE platform_iam.staff_mail_outbox SET status='cancelled',payload=NULL,lease_id=NULL,lease_until=NULL WHERE id=$1").bind(&id).execute(&mut *tx).await.map_err(|_|Error::Unavailable)?;
            tx.commit().await.map_err(|_| Error::Unavailable)?;
            return Ok(true);
        }
        let lease = uuid::Uuid::new_v4().to_string();
        sqlx::query("UPDATE platform_iam.staff_mail_outbox SET lease_id=$2,lease_until=public.ms_now()+60000,attempts=attempts+1 WHERE id=$1")
            .bind(&id).bind(&lease).execute(&mut *tx).await.map_err(|_|Error::Unavailable)?;
        let payload: Vec<u8> = row.try_get("payload").map_err(|_| Error::Unavailable)?;
        let tenant: Option<String> = row.get("scope_tenant_id");
        tx.commit().await.map_err(|_| Error::Unavailable)?;
        let send = async {
            let bytes = self.config.open(&id, &subject, &payload)?;
            #[derive(serde::Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Mail {
                recipient: String,
                link: String,
                purpose: String,
            }
            let mail: Mail = serde_json::from_slice(&bytes).map_err(|_| Error::Unavailable)?;
            let link = Zeroizing::new(mail.link);
            if mail.purpose != row.get::<String, _>("purpose") {
                return Err(Error::Unavailable);
            }
            let subject = if mail.purpose == "invite" {
                "Set up your Flare staff password"
            } else {
                "Reset your Flare staff password"
            };
            let body = Zeroizing::new(format!(
                "Open this single-use link to set your staff password:\r\n{}\r\n\r\nIf you did not request this action, ignore this email. MFA remains required. Never share this link.\r\n",
                *link
            ));
            delivery.send(&mail.recipient, subject, &body, &id).await
        };
        let sent = matches!(
            tokio::time::timeout(Duration::from_secs(10), send).await,
            Ok(Ok(()))
        );
        let mut tx = super::owner::transaction(&self.pool).await?;
        let affected = if sent {
            sqlx::query("UPDATE platform_iam.staff_mail_outbox SET status='sent',payload=NULL,sent_at=public.ms_now(),lease_id=NULL,lease_until=NULL WHERE id=$1 AND lease_id=$2 AND lease_until>public.ms_now() AND status='pending'")
                .bind(&id).bind(&lease).execute(&mut *tx).await.map_err(|_|Error::Unavailable)?.rows_affected()
        } else {
            sqlx::query("UPDATE platform_iam.staff_mail_outbox SET status=CASE WHEN attempts>=10 OR expires_at<=public.ms_now() THEN 'failed' ELSE 'pending' END,
              payload=CASE WHEN attempts>=10 OR expires_at<=public.ms_now() THEN NULL ELSE payload END,
              available_at=public.ms_now()+LEAST(300000,5000*(1::bigint<<LEAST(attempts,6))),lease_id=NULL,lease_until=NULL WHERE id=$1 AND lease_id=$2 AND lease_until>public.ms_now() AND status='pending'")
                .bind(&id).bind(&lease).execute(&mut *tx).await.map_err(|_|Error::Unavailable)?.rows_affected()
        };
        if affected != 1 {
            return Err(Error::Conflict("mail lease no longer owned".into()));
        }
        let status: String =
            sqlx::query_scalar("SELECT status FROM platform_iam.staff_mail_outbox WHERE id=$1")
                .bind(&id)
                .fetch_one(&mut *tx)
                .await
                .map_err(|_| Error::Unavailable)?;
        flare_admin_audit::api::transaction::staff_mail_delivery(
            &mut tx,
            tenant.as_deref(),
            &id,
            &lease,
            &status,
        )
        .await?;
        tx.commit().await.map_err(|_| Error::Unavailable)?;
        Ok(true)
    }
    pub async fn run(
        &self,
        delivery: Arc<dyn MailDelivery>,
        mut stop: tokio::sync::watch::Receiver<bool>,
    ) -> Result<()> {
        loop {
            if *stop.borrow_and_update() {
                return Ok(());
            }
            let work = tokio::select! {_ = stop.changed()=>return Ok(()),value=self.deliver_one(delivery.as_ref())=>value};
            let delay = match work {
                Ok(true) => Duration::from_millis(100),
                Ok(false) => Duration::from_secs(1),
                Err(_) => {
                    tracing::warn!("staff mail delivery deferred; details withheld");
                    Duration::from_secs(2)
                }
            };
            tokio::select! {_ = stop.changed()=>return Ok(()),_ = tokio::time::sleep(delay)=>{}}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn relay(port: u16, credentials: Option<(&str, &str)>) -> SmtpConfig {
        SmtpConfig {
            host: "smtp.example".into(),
            port,
            from: "ops@example.com".into(),
            credentials: credentials
                .map(|(user, password)| (user.into(), zeroize::Zeroizing::new(password.into()))),
        }
    }

    #[tokio::test]
    async fn a_relay_is_built_from_its_config_and_rejects_invalid_settings() {
        assert!(SmtpDelivery::new(relay(587, None)).is_ok());
        assert!(SmtpDelivery::new(relay(465, Some(("ops", "secret")))).is_ok());
        assert!(SmtpDelivery::new(relay(0, None)).is_err());
        assert!(SmtpDelivery::new(relay(587, Some(("", "secret")))).is_err());
        let mut bad_from = relay(587, None);
        bad_from.from = "not an address".into();
        assert!(SmtpDelivery::new(bad_from).is_err());
    }
}
