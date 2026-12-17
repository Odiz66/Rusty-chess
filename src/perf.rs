use std::collections::VecDeque;
use std::fs;
use std::time::{Duration, Instant};

const READS_KEPT: usize = 48;

const FRAME_WINDOW: Duration = Duration::from_secs(2);

const SAMPLE_EVERY: Duration = Duration::from_secs(1);

const CLOCK_TICKS: f64 = 100.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PerfStats {
    pub fps: Option<u32>,
    pub target_fps: u32,
    pub read_ms: Option<f32>,
    pub reads: Vec<f32>,
    pub cpu_self: Option<f32>,
    pub cpu_engine: Option<f32>,
    pub ram_self_mb: Option<u32>,
    pub ram_engine_mb: Option<u32>,
    pub ram_total_mb: Option<u32>,
}

pub struct Perf {
    frames: VecDeque<Instant>,
    reads: VecDeque<f32>,
    last: Option<(Instant, u64, Option<u64>)>,
    cpu_self: Option<f32>,
    cpu_engine: Option<f32>,
    ram_self: Option<u32>,
    ram_engine: Option<u32>,
    ram_total: Option<u32>,
    cpus: f64,
    sampled: Option<Instant>,
}

pub fn cpu_ticks(stat: &str) -> Option<u64> {
    let rest = &stat[stat.rfind(')')? + 1..];
    let fields: Vec<&str> = rest.split_whitespace().collect();
    let user: u64 = fields.get(11)?.parse().ok()?;
    let system: u64 = fields.get(12)?.parse().ok()?;
    Some(user + system)
}

fn kilobytes(text: &str, key: &str) -> Option<u64> {
    let line = text.lines().find(|l| l.starts_with(key))?;
    line.split_whitespace().nth(1)?.parse().ok()
}

pub fn rss_mb(status: &str) -> Option<u32> {
    kilobytes(status, "VmRSS:").map(|kb| (kb / 1024) as u32)
}

pub fn total_mb(meminfo: &str) -> Option<u32> {
    kilobytes(meminfo, "MemTotal:").map(|kb| (kb / 1024) as u32)
}

fn read_proc(pid: &str, file: &str) -> Option<String> {
    fs::read_to_string(format!("/proc/{pid}/{file}")).ok()
}

pub fn cpu_percent(ticks: u64, seconds: f64, cpus: f64) -> f32 {
    if seconds <= 0.0 || cpus <= 0.0 {
        return 0.0;
    }
    ((ticks as f64 / CLOCK_TICKS) / seconds / cpus * 100.0).clamp(0.0, 100.0) as f32
}

impl Default for Perf {
    fn default() -> Self {
        Self::new()
    }
}

impl Perf {
    pub fn new() -> Perf {
        Perf {
            frames: VecDeque::new(),
            reads: VecDeque::new(),
            last: None,
            cpu_self: None,
            cpu_engine: None,
            ram_self: None,
            ram_engine: None,
            ram_total: fs::read_to_string("/proc/meminfo")
                .ok()
                .and_then(|m| total_mb(&m)),
            cpus: std::thread::available_parallelism().map_or(1.0, |n| n.get() as f64),
            sampled: None,
        }
    }

    pub fn frame(&mut self, now: Instant) {
        self.frames.push_back(now);
        while self
            .frames
            .front()
            .is_some_and(|t| now.duration_since(*t) > FRAME_WINDOW)
        {
            self.frames.pop_front();
        }
    }

    pub fn read(&mut self, took: Duration) {
        self.reads.push_back(took.as_secs_f32() * 1000.0);
        while self.reads.len() > READS_KEPT {
            self.reads.pop_front();
        }
    }

    pub fn fps(&self) -> Option<u32> {
        let first = self.frames.front()?;
        let last = self.frames.back()?;
        let span = last.duration_since(*first).as_secs_f64();
        if self.frames.len() < 2 || span <= 0.0 {
            return None;
        }
        Some(((self.frames.len() - 1) as f64 / span).round() as u32)
    }

    pub fn sample(&mut self, engine_pid: Option<u32>, now: Instant) {
        if self
            .sampled
            .is_some_and(|t| now.duration_since(t) < SAMPLE_EVERY)
        {
            return;
        }
        self.sampled = Some(now);
        let engine = engine_pid.map(|pid| pid.to_string());
        let own = read_proc("self", "stat").and_then(|s| cpu_ticks(&s));
        let theirs = engine
            .as_deref()
            .and_then(|pid| read_proc(pid, "stat"))
            .and_then(|s| cpu_ticks(&s));
        if let (Some((then, own_then, theirs_then)), Some(own)) = (self.last, own) {
            let seconds = now.duration_since(then).as_secs_f64();
            self.cpu_self = Some(cpu_percent(
                own.saturating_sub(own_then),
                seconds,
                self.cpus,
            ));
            self.cpu_engine = match (theirs, theirs_then) {
                (Some(now_ticks), Some(then_ticks)) => Some(cpu_percent(
                    now_ticks.saturating_sub(then_ticks),
                    seconds,
                    self.cpus,
                )),
                _ => None,
            };
        }
        if let Some(own) = own {
            self.last = Some((now, own, theirs));
        }
        self.ram_self = read_proc("self", "status").and_then(|s| rss_mb(&s));
        self.ram_engine = engine
            .as_deref()
            .and_then(|pid| read_proc(pid, "status"))
            .and_then(|s| rss_mb(&s));
    }

    pub fn stats(&self, target_fps: u32, watching: bool) -> PerfStats {
        let recent: Vec<f32> = self.reads.iter().rev().take(12).copied().collect();
        PerfStats {
            fps: if watching { self.fps() } else { None },
            target_fps,
            read_ms: (!recent.is_empty()).then(|| recent.iter().sum::<f32>() / recent.len() as f32),
            reads: self.reads.iter().copied().collect(),
            cpu_self: self.cpu_self,
            cpu_engine: self.cpu_engine,
            ram_self_mb: self.ram_self,
            ram_engine_mb: self.ram_engine,
            ram_total_mb: self.ram_total,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_process_numbers() {
        let stat = "1234 (chess helper (x)) S 1 1234 1234 0 -1 4194304 5000 0 3 0 250 75 0 0 20 0 9 0 100 0 0";
        assert_eq!(cpu_ticks(stat), Some(325));
        let status = "Name:\tchess-helper\nVmPeak:\t 900000 kB\nVmRSS:\t  419430 kB\nThreads:\t9\n";
        assert_eq!(rss_mb(status), Some(409));
        assert_eq!(
            total_mb("MemTotal:       32768000 kB\nMemFree: 1 kB\n"),
            Some(32000)
        );
        assert_eq!(cpu_percent(200, 1.0, 4.0), 50.0);
        assert_eq!(cpu_percent(10, 0.0, 4.0), 0.0);
        assert_eq!(cpu_percent(10_000, 1.0, 2.0), 100.0);
    }

    #[test]
    fn counts_reads_and_measures_itself() {
        let mut perf = Perf::new();
        let start = Instant::now();
        for i in 0..9 {
            perf.frame(start + Duration::from_millis(250 * i));
            perf.read(Duration::from_millis(30 + i));
        }
        assert_eq!(perf.fps(), Some(4));
        let stats = perf.stats(4, true);
        assert_eq!(stats.reads.len(), 9);
        assert!(stats.read_ms.unwrap() > 30.0 && stats.read_ms.unwrap() < 40.0);
        assert_eq!(perf.stats(4, false).fps, None);
        for _ in 0..100 {
            perf.read(Duration::from_millis(5));
        }
        assert_eq!(perf.stats(4, true).reads.len(), READS_KEPT);
        perf.sample(Some(std::process::id()), start);
        perf.sample(
            Some(std::process::id()),
            start + Duration::from_millis(1500),
        );
        assert!(perf.ram_self.is_some_and(|mb| mb > 0));
        assert!(perf.cpu_self.is_some());
        assert!(perf.ram_total.is_some_and(|mb| mb > 0));
    }
}
