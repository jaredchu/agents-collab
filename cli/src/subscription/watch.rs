//! Live terminal view of the same read-only probes as the one-shot report.

mod view;

use super::{ProbeOptions, Provider, ProviderReport, runner::SystemRunner};
use crossterm::{
    cursor::{Hide, Show},
    event::{self, Event, KeyCode, KeyEventKind, KeyModifiers},
    execute,
    terminal::{self, EnterAlternateScreen, LeaveAlternateScreen},
};
use signal_hook::{SigId, consts::signal, flag, low_level};
use std::{
    io::{self, IsTerminal, Write},
    num::NonZeroU64,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use view::{ProviderView, dashboard};

const DEFAULT_INTERVAL_SECS: u64 = 60;

pub fn run(seconds: Option<NonZeroU64>, options: ProbeOptions) -> io::Result<()> {
    let interval = Duration::from_secs(seconds.map_or(DEFAULT_INTERVAL_SECS, NonZeroU64::get));
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err(io::Error::other(
            "subscription watch needs a terminal; use subscription status for redirected output",
        ));
    }
    if std::env::var("TERM").is_ok_and(|term| term == "dumb") {
        return Err(io::Error::other(
            "subscription watch needs a terminal with screen controls",
        ));
    }

    let stop = Arc::new(AtomicBool::new(false));
    let _signals = StopSignals::register(&stop)?;
    let mut screen = Screen::enter()?;
    let mut size = terminal::size()?;
    let mut scroll = 0usize;
    let mut providers = Provider::CURRENT.map(ProviderView::new);
    let mut active: Option<Refresh> = None;
    let mut completed = None;

    while !stop.load(Ordering::Relaxed) {
        let now = Instant::now();
        let until_next = completed.map_or(Duration::ZERO, |at: Instant| {
            interval.saturating_sub(now.saturating_duration_since(at))
        });
        if active.is_none() && until_next.is_zero() {
            let agy_paused = providers.iter().any(ProviderView::agy_usage_paused);
            active = Some(Refresh::start(&stop, &options, agy_paused));
        }
        if let Some(refresh) = &mut active
            && refresh.update(&mut providers)
        {
            active = None;
            completed = Some(Instant::now());
        }

        let checking = active.is_some();
        let now = Instant::now();
        let remaining =
            completed.map(|at| interval.saturating_sub(now.saturating_duration_since(at)));
        let frame = dashboard(
            &providers,
            now,
            interval,
            remaining,
            checking,
            size,
            &mut scroll,
        )?;
        screen.draw(frame)?;

        if event::poll(Duration::from_millis(100))? {
            match event::read()? {
                Event::Resize(width, height) => size = (width, height),
                Event::Key(key) if key.kind != KeyEventKind::Release => match key.code {
                    KeyCode::Char('c' | 'C') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                        break;
                    }
                    KeyCode::Char('q') => break,
                    KeyCode::Up => scroll = scroll.saturating_sub(1),
                    KeyCode::Down => scroll = scroll.saturating_add(1),
                    _ => {}
                },
                _ => {}
            }
        }
    }
    Ok(())
}

struct Refresh {
    stop: Arc<AtomicBool>,
    jobs: [Option<io::Result<JoinHandle<ProviderReport>>>; 4],
}

impl Refresh {
    fn start(stop: &Arc<AtomicBool>, options: &ProbeOptions, agy_paused: bool) -> Self {
        let jobs = Provider::CURRENT.map(|provider| {
            if provider == Provider::Antigravity && agy_paused {
                return None;
            }
            let stop = Arc::clone(stop);
            let options = options.clone();
            Some(thread::Builder::new().spawn(move || {
                provider.probe(&mut SystemRunner::cancellable(stop), &options, true)
            }))
        });
        Self {
            stop: Arc::clone(stop),
            jobs,
        }
    }

    /// As each provider finishes, publish its result even if its siblings are
    /// slow. Completion is signalled only after every job has been reaped.
    fn update(&mut self, providers: &mut [ProviderView; 4]) -> bool {
        for (job, provider) in self.jobs.iter_mut().zip(providers) {
            if matches!(job, Some(Ok(handle)) if !handle.is_finished()) {
                continue;
            }
            if let Some(done) = job.take() {
                provider.checked(
                    done.ok().and_then(|handle| handle.join().ok()),
                    Instant::now(),
                );
            }
        }
        self.jobs.iter().all(Option::is_none)
    }
}

impl Drop for Refresh {
    fn drop(&mut self) {
        if self.jobs.iter().any(Option::is_some) {
            self.stop.store(true, Ordering::Relaxed);
            for handle in self.jobs.iter_mut().filter_map(|job| job.take()?.ok()) {
                let _ = handle.join();
            }
        }
    }
}

struct StopSignals(Vec<SigId>);

impl StopSignals {
    fn register(stop: &Arc<AtomicBool>) -> io::Result<Self> {
        let mut handlers = Self(Vec::new());
        for signal in [signal::SIGINT, signal::SIGTERM, signal::SIGHUP] {
            handlers.0.push(flag::register(signal, Arc::clone(stop))?);
        }
        Ok(handlers)
    }
}

impl Drop for StopSignals {
    fn drop(&mut self) {
        for id in self.0.drain(..) {
            low_level::unregister(id);
        }
    }
}

struct Screen {
    out: io::Stdout,
    previous: Vec<u8>,
}

impl Screen {
    fn enter() -> io::Result<Self> {
        terminal::enable_raw_mode()?;
        let mut screen = Self {
            out: io::stdout(),
            previous: Vec::new(),
        };
        execute!(screen.out, EnterAlternateScreen, Hide)?;
        Ok(screen)
    }

    fn draw(&mut self, frame: Vec<u8>) -> io::Result<()> {
        if frame != self.previous {
            let mut out = self.out.lock();
            out.write_all(&frame)?;
            out.flush()?;
            self.previous = frame;
        }
        Ok(())
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        let _ = execute!(self.out, Show, LeaveAlternateScreen);
        let _ = terminal::disable_raw_mode();
    }
}
