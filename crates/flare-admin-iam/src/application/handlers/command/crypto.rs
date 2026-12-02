//! 密码等对称侧密码学能力（Argon2 PHC 字符串，与常见 `password_hash` crate 生态对齐）。
//!
//! Argon2id 默认参数（m=19456 KiB、t=2、p=1）每次计算要 19 MiB 工作内存。每次都新分配、
//! 用完释放时，glibc 释放第一块直接 mmap 的大块后会把动态 mmap 阈值抬到约 19 MiB，此后
//! 这些块都落进 arena 堆，释放后的空洞被小对象钉住、不归还系统，常驻内存随登录与改密
//! 轮次成块上涨（flare-user 的同一问题与修法见 flare-im-server-common 的 `auth::password`）。
//!
//! 现在由 [`Argon2Pool`] 统一执行：同时进行的计算数有上界（可用 CPU 数夹在 2 到 4 之间），
//! 每个并发槽一块工作内存，首次用到时分配，之后复用、不释放，常驻工作内存因此至多
//! 上界 × 19 MiB。哈希串格式与 `Argon2::default()` 逐字节相同，已有哈希照常校验；
//! 参数更大的旧哈希按次单独分配内存。
//!
//! 计算不在调用方的 async worker 上做：先在异步信号量上等一个并发槽（等待时让出
//! worker），拿到后在 tokio 的阻塞线程池里算。此前池是同步的，超过上界的调用方在
//! worker 线程上等 Condvar，并发登录多于上界时会把 worker 全部占住，同一运行时上的
//! 健康检查等请求都跟着停住（W9-D 复审）；即使不超上界，每次几十毫秒的计算也占着 worker。
//! 所以 [`hash_password`] 与 [`verify_password`] 是 async 的，须在 tokio 运行时里调用。

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use argon2::password_hash::rand_core::{OsRng, RngCore};
use argon2::password_hash::{Output, ParamsString, PasswordHash, Salt, SaltString};
use argon2::{Algorithm, Argon2, Block, Params, Version};
use tokio::sync::Semaphore;

use crate::error::IamCoreError;

pub async fn hash_password(plain: &str) -> Result<String, IamCoreError> {
    if plain.len() < 6 || plain.len() > 256 {
        return Err(IamCoreError::Validation("error.password.length".into()));
    }
    Argon2Pool::global().hash(plain).await
}

pub async fn verify_password(plain: &str, phc: &str) -> bool {
    Argon2Pool::global().verify(plain, phc).await
}

/// Generate an unpredictable reset password from the OS random source.
pub fn random_password() -> String {
    let mut bytes = [0u8; 24];
    OsRng.fill_bytes(&mut bytes);
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// 由 CPU 数推出的上界的下限：CPU 配额不足一核（向下取整为 1）时仍允许两个计算交错。
const MIN_CONCURRENCY: usize = 2;
/// 上界：常驻工作内存最多 4 × 19 MiB。
const MAX_CONCURRENCY: usize = 4;

/// 按可用并行度取并发上界，夹在 [`MIN_CONCURRENCY`, `MAX_CONCURRENCY`] 之间。
pub fn limit_for(parallelism: usize) -> usize {
    parallelism.clamp(MIN_CONCURRENCY, MAX_CONCURRENCY)
}

/// 本进程的并发上界（`available_parallelism` 会计入 cgroup 的 CPU 配额）。
pub fn default_limit() -> usize {
    limit_for(std::thread::available_parallelism().map_or(1, |n| n.get()))
}

/// 有界的 Argon2 执行器：信号量的许可数就是并发上界，持有许可的计算各占一块工作内存，
/// 所以分配过的块数不超过上界。
pub struct Argon2Pool {
    permits: Arc<Semaphore>,
    memory: Arc<MemorySlots>,
    params: Params,
    limit: usize,
}

/// 空闲的工作内存块。
struct MemorySlots {
    idle: Mutex<Vec<Box<[Block]>>>,
    /// 迄今分配过的块数，恒不超过上界。
    allocated: AtomicUsize,
    /// 一块的大小（按池的参数）。
    blocks: usize,
}

impl MemorySlots {
    fn take(&self) -> Box<[Block]> {
        let reused = self
            .idle
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .pop();
        // 19 MiB 清零在锁外做，不挡其他归还与借出。
        reused.unwrap_or_else(|| {
            self.allocated.fetch_add(1, Ordering::Relaxed);
            vec![Block::default(); self.blocks].into_boxed_slice()
        })
    }

    fn give_back(&self, buffer: Box<[Block]>) {
        self.idle
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(buffer);
    }
}

/// 借出的一块工作内存：计算正常结束或 panic，drop 时都还回池里。
struct Lease {
    slots: Arc<MemorySlots>,
    buffer: Option<Box<[Block]>>,
}

impl Lease {
    fn take(slots: &Arc<MemorySlots>) -> Self {
        Self {
            buffer: Some(slots.take()),
            slots: Arc::clone(slots),
        }
    }

    fn buffer(&mut self) -> &mut [Block] {
        self.buffer
            .as_deref_mut()
            .expect("a lease holds its buffer until dropped")
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        if let Some(buffer) = self.buffer.take() {
            self.slots.give_back(buffer);
        }
    }
}

impl Argon2Pool {
    /// 进程级共享池：默认参数，上界见 [`default_limit`]。
    pub fn global() -> &'static Self {
        static POOL: OnceLock<Argon2Pool> = OnceLock::new();
        POOL.get_or_init(|| Self::new(default_limit()))
    }

    /// 默认参数（argon2 默认的 Argon2id v0x13）的池。
    pub fn new(limit: usize) -> Self {
        Self::with_params(limit, Params::default())
    }

    /// 指定新哈希所用参数的池；工作内存按这组参数分配。
    pub fn with_params(limit: usize, params: Params) -> Self {
        let limit = limit.max(1);
        Self {
            permits: Arc::new(Semaphore::new(limit)),
            memory: Arc::new(MemorySlots {
                idle: Mutex::new(Vec::with_capacity(limit)),
                allocated: AtomicUsize::new(0),
                blocks: params.block_count(),
            }),
            params,
            limit,
        }
    }

    pub fn limit(&self) -> usize {
        self.limit
    }

    /// 迄今分配过的工作内存块数，恒不超过 [`Self::limit`]。
    pub fn allocated_buffers(&self) -> usize {
        self.memory.allocated.load(Ordering::Relaxed)
    }

    pub async fn hash(&self, plain: &str) -> Result<String, IamCoreError> {
        let plain = plain.as_bytes().to_vec();
        let params = self.params.clone();
        self.run(move |memory| {
            let salt = SaltString::generate(&mut OsRng);
            hash_with_memory(&plain, &salt, params, memory)
        })
        .await?
        .map_err(|e| IamCoreError::Cryptography(e.to_string()))
    }

    /// 参数取自哈希串本身；格式错误不占计算槽。
    pub async fn verify(&self, plain: &str, phc: &str) -> bool {
        if PasswordHash::new(phc).is_err() {
            return false;
        }
        let plain = plain.as_bytes().to_vec();
        let phc = phc.to_owned();
        self.run(move |memory| {
            PasswordHash::new(&phc).is_ok_and(|parsed| verify_with_memory(&plain, &parsed, memory))
        })
        .await
        .unwrap_or(false)
    }

    /// 等到一个并发槽，在阻塞线程池上借一块工作内存执行 `job`。
    ///
    /// 等槽是异步的，不占 worker。许可与内存都移进阻塞任务、由它算完后归还：调用方的
    /// future 被取消（客户端断开、超时）时计算仍在进行，许可要等它真正结束才释放，
    /// 否则上界会被突破。
    async fn run<T, F>(&self, job: F) -> Result<T, IamCoreError>
    where
        T: Send + 'static,
        F: FnOnce(&mut [Block]) -> T + Send + 'static,
    {
        let permit = Arc::clone(&self.permits)
            .acquire_owned()
            .await
            .map_err(|_| IamCoreError::Cryptography("password hasher closed".into()))?;
        let memory = Arc::clone(&self.memory);
        tokio::task::spawn_blocking(move || {
            // 先还内存再释放许可，下一个拿到许可的任务才必能取到这块内存。局部变量按声明
            // 的逆序 drop，`lease` 在后，正常结束与 panic 时都先于许可还回。
            let _permit = permit;
            let mut lease = Lease::take(&memory);
            job(lease.buffer())
        })
        .await
        .map_err(|e| IamCoreError::Cryptography(format!("password task failed: {e}")))
    }
}

/// 与 `Argon2::hash_password` 相同的计算与 PHC 编码，只是工作内存由调用方提供。
fn hash_with_memory(
    password: &[u8],
    salt: &SaltString,
    params: Params,
    memory: &mut [Block],
) -> Result<String, argon2::password_hash::Error> {
    let salt = salt.as_salt();
    let mut salt_bytes = [0u8; Salt::MAX_LENGTH];
    let salt_bytes = salt.decode_b64(&mut salt_bytes)?;
    let output_len = params.output_len().unwrap_or(Params::DEFAULT_OUTPUT_LEN);
    let params_string = ParamsString::try_from(&params)?;
    let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let output = Output::init_with(output_len, |out| {
        Ok(argon2.hash_password_into_with_memory(password, salt_bytes, out, &mut *memory)?)
    })?;
    let hash = PasswordHash {
        algorithm: Algorithm::Argon2id.ident(),
        version: Some(Version::V0x13.into()),
        params: params_string,
        salt: Some(salt),
        hash: Some(output),
    };
    Ok(hash.to_string())
}

/// 与 `Argon2::verify_password` 相同：按哈希串里的算法、版本与参数重算后常量时间比较。
fn verify_with_memory(password: &[u8], hash: &PasswordHash<'_>, memory: &mut [Block]) -> bool {
    let (Some(salt), Some(expected)) = (&hash.salt, &hash.hash) else {
        return false;
    };
    let Ok(algorithm) = Algorithm::try_from(hash.algorithm) else {
        return false;
    };
    let Ok(version) = hash.version.map(Version::try_from).transpose() else {
        return false;
    };
    let Ok(params) = Params::try_from(hash) else {
        return false;
    };
    let mut salt_bytes = [0u8; Salt::MAX_LENGTH];
    let Ok(salt_bytes) = salt.decode_b64(&mut salt_bytes) else {
        return false;
    };
    let blocks = params.block_count();
    let argon2 = Argon2::new(algorithm, version.unwrap_or_default(), params);
    let compute = |memory: &mut [Block]| {
        Output::init_with(expected.len(), |out| {
            Ok(argon2.hash_password_into_with_memory(password, salt_bytes, out, memory)?)
        })
    };
    let computed = if blocks <= memory.len() {
        compute(memory)
    } else {
        // 参数比池的大（少见的旧哈希）：这一次单独分配。
        compute(vec![Block::default(); blocks].as_mut_slice())
    };
    // `Output` 的相等比较是常量时间的。
    computed.is_ok_and(|computed| computed == *expected)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    use argon2::{PasswordHasher, PasswordVerifier};

    use super::*;

    /// 测试用小参数：debug 构建下默认参数一次要算很久。
    fn small_params() -> Params {
        Params::new(64, 1, 1, None).unwrap()
    }

    #[test]
    fn limit_is_clamped_between_two_and_four() {
        for (parallelism, limit) in [(0, 2), (1, 2), (2, 2), (3, 3), (4, 4), (64, 4)] {
            assert_eq!(limit_for(parallelism), limit, "{parallelism}");
        }
        assert!((MIN_CONCURRENCY..=MAX_CONCURRENCY).contains(&default_limit()));
    }

    #[test]
    fn phc_string_is_byte_identical_to_argon2_default() {
        let salt = SaltString::generate(&mut OsRng);
        let expected = Argon2::default()
            .hash_password(b"correct horse battery", &salt)
            .unwrap()
            .to_string();
        let mut memory = vec![Block::default(); Params::default().block_count()];
        let actual = hash_with_memory(
            b"correct horse battery",
            &salt,
            Params::default(),
            &mut memory,
        )
        .unwrap();
        assert_eq!(actual, expected);
        assert!(actual.starts_with("$argon2id$v=19$m=19456,t=2,p=1$"));
    }

    #[tokio::test]
    async fn hashes_verify_both_ways_with_the_argon2_crate() {
        let ours = hash_password("Passw0rd!-long").await.unwrap();
        let parsed = PasswordHash::new(&ours).unwrap();
        assert!(
            Argon2::default()
                .verify_password(b"Passw0rd!-long", &parsed)
                .is_ok()
        );
        assert!(
            Argon2::default()
                .verify_password(b"wrong-password", &parsed)
                .is_err()
        );
        let salt = SaltString::generate(&mut OsRng);
        let theirs = Argon2::default()
            .hash_password(b"Passw0rd!-long", &salt)
            .unwrap()
            .to_string();
        assert!(verify_password("Passw0rd!-long", &theirs).await);
        assert!(!verify_password("Passw0rd?-long", &theirs).await);
        assert!(!verify_password("Passw0rd!-long", "not a phc string").await);
        assert!(matches!(
            hash_password("short").await,
            Err(IamCoreError::Validation(_))
        ));
    }

    #[tokio::test]
    async fn hashes_with_other_algorithms_and_params_still_verify() {
        // 池按小参数分配；分别校验比它小（共用池内存）和比它大（单独分配）的哈希。
        let pool = Argon2Pool::with_params(1, Params::new(256, 1, 1, None).unwrap());
        for (algorithm, version, params) in [
            (
                Algorithm::Argon2i,
                Version::V0x10,
                Params::new(128, 3, 2, None).unwrap(),
            ),
            (
                Algorithm::Argon2d,
                Version::V0x13,
                Params::new(64, 1, 1, Some(48)).unwrap(),
            ),
            (
                Algorithm::Argon2id,
                Version::V0x13,
                Params::new(2048, 1, 2, None).unwrap(),
            ),
        ] {
            let salt = SaltString::generate(&mut OsRng);
            let stored = Argon2::new(algorithm, version, params)
                .hash_password(b"legacy-secret", &salt)
                .unwrap()
                .to_string();
            assert!(pool.verify("legacy-secret", &stored).await, "{stored}");
            assert!(!pool.verify("legacy-secreT", &stored).await, "{stored}");
        }
        assert_eq!(pool.allocated_buffers(), 1);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn concurrency_and_working_memory_stay_within_the_limit() {
        let pool = Arc::new(Argon2Pool::with_params(2, small_params()));
        let current = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));
        let tasks: Vec<_> = (0..12)
            .map(|_| {
                let (pool, current, peak) = (pool.clone(), current.clone(), peak.clone());
                tokio::spawn(async move {
                    pool.run(move |_memory| {
                        let now = current.fetch_add(1, Ordering::SeqCst) + 1;
                        peak.fetch_max(now, Ordering::SeqCst);
                        std::thread::sleep(Duration::from_millis(20));
                        current.fetch_sub(1, Ordering::SeqCst);
                    })
                    .await
                    .unwrap()
                })
            })
            .collect();
        for task in tasks {
            task.await.unwrap();
        }
        assert_eq!(peak.load(Ordering::SeqCst), 2);
        assert_eq!(pool.allocated_buffers(), 2);

        // 真实哈希与校验也走同一组内存。
        let tasks: Vec<_> = (0..6)
            .map(|i| {
                let pool = pool.clone();
                tokio::spawn(async move {
                    let hash = pool.hash(&format!("pw-{i}")).await.unwrap();
                    assert!(pool.verify(&format!("pw-{i}"), &hash).await);
                })
            })
            .collect();
        for task in tasks {
            task.await.unwrap();
        }
        assert_eq!(pool.allocated_buffers(), 2);
    }

    /// W9-D 复审：同步池让超过上界的调用方在 worker 上等 Condvar，计算本身也占着
    /// worker；并发登录一多，同一运行时上的健康检查都停住。这里只有一个 worker，
    /// 四个各算 150 ms 的任务排在上界为 1 的池上，同一 worker 上每 5 ms 一跳的
    /// 「健康检查」不能被挡住。
    #[tokio::test(flavor = "current_thread")]
    async fn a_saturated_pool_never_blocks_the_runtime() {
        let pool = Arc::new(Argon2Pool::with_params(1, small_params()));
        let jobs: Vec<_> = (0..4)
            .map(|_| {
                let pool = pool.clone();
                tokio::spawn(async move {
                    pool.run(|_memory| std::thread::sleep(Duration::from_millis(150)))
                        .await
                        .unwrap()
                })
            })
            .collect();
        let started = Instant::now();
        let mut longest = Duration::ZERO;
        let mut ticks = 0;
        while !jobs.iter().all(|job| job.is_finished()) {
            let before = Instant::now();
            tokio::time::sleep(Duration::from_millis(5)).await;
            longest = longest.max(before.elapsed());
            ticks += 1;
            assert!(
                started.elapsed() < Duration::from_secs(10),
                "jobs never finished"
            );
        }
        for job in jobs {
            job.await.unwrap();
        }
        // 四个任务串行至少 600 ms；其间心跳一直在跳，最长一次停顿远小于一个任务。
        assert!(started.elapsed() >= Duration::from_millis(600));
        assert!(ticks >= 20, "{ticks} ticks");
        assert!(
            longest < Duration::from_millis(100),
            "the runtime stalled for {longest:?} while the pool was saturated"
        );
        assert_eq!(pool.allocated_buffers(), 1);
    }

    /// 调用方被取消（客户端断开）时计算仍在进行，它的槽要等计算结束才空出来。
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_cancelled_caller_keeps_its_slot_until_the_computation_ends() {
        let pool = Arc::new(Argon2Pool::with_params(1, small_params()));
        let running = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));
        let job = |running: Arc<AtomicUsize>, peak: Arc<AtomicUsize>| {
            move |_memory: &mut [Block]| {
                let now = running.fetch_add(1, Ordering::SeqCst) + 1;
                peak.fetch_max(now, Ordering::SeqCst);
                std::thread::sleep(Duration::from_millis(200));
                running.fetch_sub(1, Ordering::SeqCst);
            }
        };
        let first = {
            let (pool, job) = (pool.clone(), job(running.clone(), peak.clone()));
            tokio::spawn(async move { pool.run(job).await })
        };
        while running.load(Ordering::SeqCst) == 0 {
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
        first.abort();
        assert!(first.await.unwrap_err().is_cancelled());
        let started = Instant::now();
        pool.run(job(running.clone(), peak.clone())).await.unwrap();
        // 第二个计算等到第一个算完才开始。
        assert_eq!(peak.load(Ordering::SeqCst), 1);
        assert!(started.elapsed() >= Duration::from_millis(300));
        assert_eq!(pool.allocated_buffers(), 1);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_panicking_computation_gives_its_buffer_and_slot_back() {
        let pool = Argon2Pool::with_params(2, small_params());
        let panicked = pool
            .run::<(), _>(|_memory| panic!("argon2 job panicked on purpose"))
            .await;
        assert!(matches!(panicked, Err(IamCoreError::Cryptography(_))));
        // Its buffer is reused and its slot is free: no second allocation.
        let hash = pool.hash("pw-after-panic").await.unwrap();
        assert!(pool.verify("pw-after-panic", &hash).await);
        assert_eq!(pool.allocated_buffers(), 1);
        assert_eq!(pool.permits.available_permits(), 2);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn the_crate_functions_hash_on_the_shared_bounded_pool() {
        let tasks: Vec<_> = (0..6)
            .map(|i| {
                tokio::spawn(async move {
                    let plain = format!("shared-pool-password-{i}");
                    let hash = hash_password(&plain).await.unwrap();
                    assert!(verify_password(&plain, &hash).await);
                })
            })
            .collect();
        for task in tasks {
            task.await.unwrap();
        }
        let pool = Argon2Pool::global();
        assert!(
            (1..=pool.limit()).contains(&pool.allocated_buffers()),
            "{} buffers for a limit of {}",
            pool.allocated_buffers(),
            pool.limit()
        );
    }

    #[test]
    fn random_passwords_are_long_and_distinct() {
        let (a, b) = (random_password(), random_password());
        assert_eq!(a.len(), 48);
        assert_ne!(a, b);
    }
}
