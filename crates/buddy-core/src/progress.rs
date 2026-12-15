use std::time::{Duration, Instant};

/// Smoothed speed (exponential moving average, alpha 0.3 per second).
pub struct SpeedMeter {
    last_bytes: u64,
    last: Instant,
    pub speed: f64,
}

impl SpeedMeter {
    pub fn new(bytes: u64) -> Self {
        Self {
            last_bytes: bytes,
            last: Instant::now(),
            speed: 0.0,
        }
    }

    pub fn tick(&mut self, total: u64, now: Instant) -> u64 {
        let dt = now.duration_since(self.last).as_secs_f64();
        if dt > 0.0 {
            let inst = total.saturating_sub(self.last_bytes) as f64 / dt;
            let alpha = 1.0 - 0.7f64.powf(dt);
            self.speed = if self.speed == 0.0 {
                inst
            } else {
                self.speed + alpha * (inst - self.speed)
            };
            self.last_bytes = total;
            self.last = now;
        }
        self.speed as u64
    }

    pub fn reset(&mut self, bytes: u64) {
        *self = Self::new(bytes);
    }
}

pub fn eta(remaining: u64, speed: u64) -> Option<Duration> {
    (speed > 0).then(|| Duration::from_secs(remaining / speed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converges_to_constant_rate() {
        let mut m = SpeedMeter::new(0);
        let t0 = m.last;
        let mut total = 0;
        for i in 1..=20 {
            total += 1_000_000;
            m.tick(total, t0 + Duration::from_secs(i));
        }
        assert!((m.speed - 1_000_000.0).abs() < 1000.0);
    }

    #[test]
    fn eta_math() {
        assert_eq!(eta(1000, 100), Some(Duration::from_secs(10)));
        assert_eq!(eta(1000, 0), None);
    }
}
