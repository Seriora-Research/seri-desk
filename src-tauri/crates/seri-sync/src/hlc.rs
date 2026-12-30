use std::cmp::Ordering;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hlc {
    pub wall_ms: i64,
    pub counter: u32,
    pub device_id: String,
}

impl Hlc {
    pub fn new(wall_ms: i64, counter: u32, device_id: impl Into<String>) -> Self {
        Self {
            wall_ms: wall_ms.max(0),
            counter,
            device_id: device_id.into(),
        }
    }

    pub fn format_key(&self) -> String {
        format!(
            "{:016}-{:06}-{}",
            self.wall_ms.max(0),
            self.counter,
            self.device_id
        )
    }

    pub fn parse_key(raw: &str) -> Option<Self> {
        let mut parts = raw.splitn(3, '-');
        let wall_ms = parts.next()?.parse::<i64>().ok()?;
        let counter = parts.next()?.parse::<u32>().ok()?;
        let device_id = parts.next()?.trim();
        if device_id.is_empty() {
            return None;
        }
        Some(Self {
            wall_ms,
            counter,
            device_id: device_id.to_string(),
        })
    }

    pub fn tick(&mut self, physical_now_ms: i64) -> String {
        let phys = physical_now_ms.max(0);
        if phys > self.wall_ms {
            self.wall_ms = phys;
            self.counter = 0;
        } else {
            self.counter = self.counter.saturating_add(1);
        }
        self.format_key()
    }

    pub fn receive(&mut self, remote_key: &str, physical_now_ms: i64) -> String {
        let phys = physical_now_ms.max(0);
        let Some(remote) = Self::parse_key(remote_key) else {
            return self.tick(phys);
        };
        let max_wall = phys.max(self.wall_ms).max(remote.wall_ms);
        if max_wall == self.wall_ms && max_wall == remote.wall_ms {
            self.counter = self.counter.max(remote.counter).saturating_add(1);
        } else if max_wall == self.wall_ms {
            self.counter = self.counter.saturating_add(1);
        } else if max_wall == remote.wall_ms {
            self.wall_ms = max_wall;
            self.counter = remote.counter.saturating_add(1);
        } else {
            self.wall_ms = max_wall;
            self.counter = 0;
        }
        self.format_key()
    }
}

impl Ord for Hlc {
    fn cmp(&self, other: &Self) -> Ordering {
        self.wall_ms
            .cmp(&other.wall_ms)
            .then_with(|| self.counter.cmp(&other.counter))
            .then_with(|| self.device_id.cmp(&other.device_id))
    }
}

impl PartialOrd for Hlc {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hlc_tick_and_receive_preserve_strict_monotonic_order() {
        let mut a = Hlc::new(1000, 0, "dev-a");
        let t1 = a.tick(1000);
        let t2 = a.tick(900); // clock skew backwards still advances counter
        assert!(t2 > t1);

        let mut b = Hlc::new(500, 0, "dev-b");
        let t3 = b.receive(&t2, 600);
        assert!(t3 > t2);
        let parsed = Hlc::parse_key(&t3).unwrap();
        assert_eq!(parsed.wall_ms, 1000);
        assert!(parsed.counter > 1);
    }
}
