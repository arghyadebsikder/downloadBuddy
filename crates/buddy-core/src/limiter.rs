use std::{
    sync::{
        atomic::{AtomicU64, Ordering::Relaxed},
        Mutex,
    },
    time::{Duration, Instant},
};

/// Token bucket. Rate 0 = unlimited. Burst is a quarter second of rate.
/// A caller that takes more than is available goes into debt and sleeps it off,
/// so the long-run average matches the rate even with coarse timers.
pub struct Limiter {
    rate: AtomicU64,
    state: Mutex<(f64, Instant)>,
}

impl Limiter {
    pub fn new(bytes_per_sec: Option<u64>) -> Self {
        Self {
            rate: AtomicU64::new(bytes_per_sec.unwrap_or(0)),
            state: Mutex::new((0.0, Instant::now())),
        }
    }

    pub fn set_rate(&self, bytes_per_sec: Option<u64>) {
        self.rate.store(bytes_per_sec.unwrap_or(0), Relaxed);
    }

    pub async fn acquire(&self, n: u64) {
        let rate = self.rate.load(Relaxed);
        if rate == 0 {
            return;
        }
        let wait = {
            let mut s = self.state.lock().unwrap();
            let now = Instant::now();
            let burst = rate as f64 / 4.0;
            s.0 = (s.0 + now.duration_since(s.1).as_secs_f64() * rate as f64).min(burst);
            s.1 = now;
            s.0 -= n as f64;
            (s.0 < 0.0).then(|| Duration::from_secs_f64(-s.0 / rate as f64))
        };
        if let Some(w) = wait {
            tokio::time::sleep(w).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn average_rate_is_accurate() {
        let l = Limiter::new(Some(1_000_000));
        let t = Instant::now();
        let mut sent = 0u64;
        while t.elapsed() < Duration::from_secs(3) {
            l.acquire(16 * 1024).await;
            sent += 16 * 1024;
        }
        let rate = sent as f64 / t.elapsed().as_secs_f64();
        assert!((rate - 1_000_000.0).abs() < 50_000.0, "rate {rate}");
    }

    #[tokio::test]
    async fn unlimited_is_instant() {
        let l = Limiter::new(None);
        let t = Instant::now();
        for _ in 0..1000 {
            l.acquire(1 << 20).await;
        }
        assert!(t.elapsed() < Duration::from_millis(100));
    }
}
