use crate::domain::identity::{CaptchaChallenge, CaptchaProvider};
use async_trait::async_trait;
use base64::Engine;
use flare_admin_kernel::infrastructure::map_error;
use flare_admin_kernel::{Error, Result};
use hmac::{Hmac, Mac};
use rand::{Rng, rngs::OsRng};
use sha2::Sha256;
#[derive(Clone)]
pub struct Captcha {
    pub pool: sqlx::PgPool,
    pub secret: String,
}
fn digest(secret: &str, scope: &str, id: &str, answer: &str) -> Hmac<Sha256> {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes())
        .expect("HMAC accepts arbitrary key lengths");
    for value in [scope, id, answer] {
        mac.update(&(value.len() as u64).to_be_bytes());
        mac.update(value.as_bytes());
    }
    mac
}
#[async_trait]
impl CaptchaProvider for Captcha {
    async fn issue(&self, scope: &str, client: &str) -> Result<CaptchaChallenge> {
        let key = format!("captcha:{scope}:{client}");
        let attempts:i32=sqlx::query_scalar("INSERT INTO flare_captcha_throttle(key,attempts,window_at) VALUES($1,1,ms_now()) ON CONFLICT(key) DO UPDATE SET attempts=CASE WHEN flare_captcha_throttle.window_at<ms_now()-60000 THEN 1 ELSE flare_captcha_throttle.attempts+1 END,window_at=CASE WHEN flare_captcha_throttle.window_at<ms_now()-60000 THEN ms_now() ELSE flare_captcha_throttle.window_at END RETURNING attempts").bind(key).fetch_one(&self.pool).await.map_err(map_error)?;
        if attempts > 30 {
            return Err(Error::RateLimited);
        }
        let answer = (0..5)
            .map(|_| char::from(b'0' + OsRng.gen_range(0..10)))
            .collect::<String>();
        let id = flare_admin_kernel::random_password();
        let image = render(&answer)?;
        let hash = digest(&self.secret, scope, &id, &answer)
            .finalize()
            .into_bytes()
            .to_vec();
        let mut tx = self.pool.begin().await.map_err(map_error)?;
        sqlx::query("DELETE FROM flare_captcha_challenges WHERE expires_at<ms_now()")
            .execute(&mut *tx)
            .await
            .map_err(map_error)?;
        sqlx::query("DELETE FROM flare_captcha_throttle WHERE window_at<ms_now()-3600000")
            .execute(&mut *tx)
            .await
            .map_err(map_error)?;
        sqlx::query("INSERT INTO flare_captcha_challenges(id,scope,answer_hash,expires_at) VALUES($1,$2,$3,ms_now()+120000)").bind(&id).bind(scope).bind(hash).execute(&mut *tx).await.map_err(map_error)?;
        tx.commit().await.map_err(map_error)?;
        Ok(CaptchaChallenge {
            id,
            image: format!(
                "data:image/png;base64,{}",
                base64::engine::general_purpose::STANDARD.encode(image)
            ),
            expires_in: 120,
        })
    }
    async fn verify(&self, scope: &str, id: &str, answer: &str) -> Result<()> {
        let hash:Option<Vec<u8>>=sqlx::query_scalar("DELETE FROM flare_captcha_challenges WHERE id=$1 AND scope=$2 AND expires_at>ms_now() RETURNING answer_hash").bind(id).bind(scope).fetch_optional(&self.pool).await.map_err(map_error)?;
        let hash = hash.ok_or_else(|| Error::bad("验证码已过期或已使用，请刷新"))?;
        digest(&self.secret, scope, id, answer.trim())
            .verify_slice(&hash)
            .map_err(|_| Error::bad("验证码不正确，请重新输入"))
    }
}
fn render(answer: &str) -> Result<Vec<u8>> {
    const FONT: [[u8; 7]; 10] = [
        [14, 17, 19, 21, 25, 17, 14],
        [4, 12, 4, 4, 4, 4, 14],
        [14, 17, 1, 2, 4, 8, 31],
        [30, 1, 1, 14, 1, 1, 30],
        [2, 6, 10, 18, 31, 2, 2],
        [31, 16, 16, 30, 1, 1, 30],
        [14, 16, 16, 30, 17, 17, 14],
        [31, 1, 2, 4, 8, 8, 8],
        [14, 17, 17, 14, 17, 17, 14],
        [14, 17, 17, 15, 1, 1, 14],
    ];
    let w = 180usize;
    let h = 56usize;
    let mut pixels = vec![0u8; w * h * 3];
    for p in pixels.chunks_exact_mut(3) {
        p.copy_from_slice(&[224, 237, 247]);
    }
    for (i, ch) in answer.bytes().enumerate() {
        let offset = OsRng.gen_range(8..17);
        let skew: f32 = OsRng.gen_range(-0.17..0.17);
        for (y, row) in FONT[(ch - b'0') as usize].iter().enumerate() {
            for x in 0..5 {
                if row & (1 << (4 - x)) != 0 {
                    for sy in 0..4 {
                        for sx in 0..4 {
                            let py = offset + y * 4 + sy;
                            let px = (12 + i * 32 + x * 4 + sx) as i32
                                + ((py as f32 - 28.0) * skew) as i32;
                            if px >= 0 && (px as usize) < w && py < h {
                                let p = (py * w + px as usize) * 3;
                                pixels[p..p + 3].copy_from_slice(&[30, 68, 112]);
                            }
                        }
                    }
                }
            }
        }
    }
    for _ in 0..190 {
        let p = OsRng.gen_range(0..w * h) * 3;
        pixels[p..p + 3].copy_from_slice(&[110, 161, 184]);
    }
    let mut out = Vec::new();
    {
        let mut e = png::Encoder::new(&mut out, w as u32, h as u32);
        e.set_color(png::ColorType::Rgb);
        e.set_depth(png::BitDepth::Eight);
        e.write_header()
            .map_err(|_| Error::Unavailable)?
            .write_image_data(&pixels)
            .map_err(|_| Error::Unavailable)?;
    }
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn raster_has_no_plain_answer() {
        let bytes = render("12345").unwrap();
        assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
        assert!(!bytes.windows(5).any(|w| w == b"12345"));
    }
}
