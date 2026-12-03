use super::super::claude_stream::{self, RefreshError, RefreshOutcome, RefreshPolicy};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

pub(super) struct ClaudeSchedule {
    path: PathBuf,
    model: String,
    interval: Duration,
    stop: Arc<AtomicBool>,
    next: Option<Instant>,
    job: Option<JoinHandle<Result<RefreshOutcome, RefreshError>>>,
    failures: u32,
    note: String,
}

impl ClaudeSchedule {
    pub(super) fn new(
        path: PathBuf,
        model: String,
        interval: Duration,
        stop: Arc<AtomicBool>,
        now: Instant,
    ) -> Self {
        Self {
            path,
            model,
            interval,
            stop,
            next: Some(now),
            job: None,
            failures: 0,
            note: String::new(),
        }
    }

    pub(super) fn tick(&mut self, now: Instant) {
        if let Some(job) = &self.job {
            if !job.is_finished() {
                return;
            }
            match self.job.take().expect("refresh worker is present").join() {
                Ok(result) => self.completed(result, now),
                Err(_) => self.pause("refresh worker stopped"),
            }
        }
        if !self.next.is_some_and(|next| now >= next) || self.stop.load(Ordering::Relaxed) {
            return;
        }
        let policy = RefreshPolicy {
            interval: self.interval,
            retry_delay: self.retry_delay(),
        };
        let (path, model, stop) = (
            self.path.clone(),
            self.model.clone(),
            Arc::clone(&self.stop),
        );
        match thread::Builder::new()
            .spawn(move || claude_stream::refresh_quota(&path, &model, stop, Some(policy), || {}))
        {
            Ok(job) => self.job = Some(job),
            Err(_) => self.pause("could not start refresh worker"),
        }
    }

    fn completed(&mut self, result: Result<RefreshOutcome, RefreshError>, now: Instant) {
        let delay = match result {
            Ok(RefreshOutcome::Deferred(delay)) => delay,
            Ok(RefreshOutcome::Updated {
                using_credits: true,
                ..
            }) => {
                self.pause("Claude reported usage credits");
                return;
            }
            Ok(RefreshOutcome::Updated { delay, .. }) => {
                self.failures = 0;
                self.note = "snapshot updated".into();
                self.interval.max(delay)
            }
            Err(RefreshError::Pause(error)) => {
                self.pause(&error.to_string());
                return;
            }
            Err(RefreshError::Retry(error)) => {
                self.note = format!("last attempt failed ({error})");
                let delay = self.retry_delay();
                self.failures = self.failures.saturating_add(1);
                delay
            }
        };
        self.next = now.checked_add(delay);
        if self.next.is_none() {
            self.pause("next attempt is outside the supported time range");
        }
    }

    fn retry_delay(&self) -> Duration {
        let ceiling = self.interval.max(Duration::from_secs(4 * 3600));
        self.interval
            .saturating_mul(2 << self.failures.min(8))
            .min(ceiling)
    }

    fn pause(&mut self, reason: &str) {
        self.next = None;
        self.note = format!("paused ({reason})");
    }

    pub(super) fn status(&self, now: Instant) -> String {
        let label = "Scheduled Claude refresh";
        if self.job.is_some() {
            return format!(
                "{label}: checking {model} (uses allowance or credits)",
                model = self.model
            );
        }
        let Some(next) = self.next else {
            return format!("{label}: {}", self.note);
        };
        let seconds = next.saturating_duration_since(now).as_secs();
        let minutes = seconds.div_ceil(60);
        let note = if self.note.is_empty() {
            String::new()
        } else {
            format!("{}; ", self.note)
        };
        format!("{label}: {note}next check in {minutes}m")
    }
}

impl Drop for ClaudeSchedule {
    fn drop(&mut self) {
        if let Some(job) = self.job.take() {
            self.stop.store(true, Ordering::Relaxed);
            let _ = job.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io;

    #[test]
    fn delays_are_based_on_completion_and_failures_back_off() {
        let now = Instant::now();
        let stop = Arc::new(AtomicBool::new(false));
        let interval = Duration::from_secs(1800);
        let mut schedule = ClaudeSchedule::new(PathBuf::new(), "model".into(), interval, stop, now);
        let failure = || Err(RefreshError::Retry(io::Error::other("timeout")));
        let completed = now + Duration::from_secs(10);
        schedule.completed(failure(), completed);
        assert_eq!(schedule.next, Some(completed + interval * 2));
        schedule.completed(failure(), completed);
        assert_eq!(schedule.next, Some(completed + interval * 4));
        schedule.completed(
            Ok(RefreshOutcome::Updated {
                windows: "five_hour".into(),
                delay: Duration::from_secs(10_000),
                using_credits: false,
            }),
            completed,
        );
        assert_eq!(schedule.next, Some(completed + Duration::from_secs(10_000)));
        assert_eq!(schedule.failures, 0);
        schedule.completed(
            Err(RefreshError::Pause(io::Error::other("auth"))),
            completed,
        );
        assert!(schedule.next.is_none());
        assert!(schedule.status(completed).contains("paused"));
    }
}
