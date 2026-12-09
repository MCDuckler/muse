//! Frame times: the gaps between renders over the last two seconds, shown in the status bar
//! and kept in REPORT for `--smoke`.
use std::{collections::VecDeque, sync::Mutex, time::Instant};

pub static REPORT: Mutex<String> = Mutex::new(String::new());

#[derive(Default)]
pub struct Frames {
    last: Option<Instant>,
    gaps: VecDeque<(Instant, f32)>,
    total: u64,
}

impl Frames {
    pub fn mark(&mut self) {
        let now = Instant::now();
        if let Some(l) = self.last {
            self.gaps.push_back((now, (now - l).as_secs_f32() * 1000.0));
        }
        self.last = Some(now);
        self.total += 1;
        while self.gaps.front().is_some_and(|(t, _)| now.duration_since(*t).as_secs_f32() > 2.0) {
            self.gaps.pop_front();
        }
        *REPORT.lock().unwrap() = self.summary();
    }

    pub fn summary(&self) -> String {
        if self.gaps.is_empty() {
            return format!("frames {}", self.total);
        }
        let mut g: Vec<f32> = self.gaps.iter().map(|(_, ms)| *ms).collect();
        g.sort_by(f32::total_cmp);
        let avg = g.iter().sum::<f32>() / g.len() as f32;
        let p99 = g[((g.len() as f32 * 0.99) as usize).min(g.len() - 1)];
        format!("frames {}  ·  {:.0} fps  ·  avg {:.2} ms  ·  p99 {:.2} ms", self.total, 1000.0 / avg, avg, p99)
    }
}
