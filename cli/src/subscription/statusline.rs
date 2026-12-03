//! Opt-in local capture of Claude Code's documented status-line rate limits.

use super::{
    Evidence, Percentage, PercentageBasis, QuotaRow, Reason, Surface,
    claude::{self, Account},
    codex::utc_timestamp,
    runner::SystemRunner,
    snapshot_file::SnapshotFile,
};
use crate::storage;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, VecDeque},
    fs::{File, TryLockError},
    io::{self, Read},
    path::Path,
    thread,
    time::{Duration, Instant},
};

pub(super) const SOURCE: Surface = Surface::ClaudeStatusLine;
const STREAM_SOURCE: Surface = Surface::ClaudeDelegateStream;
const MAX_INPUT: u64 = 256 * 1024;
const MAX_SNAPSHOT: u64 = 16 * 1024;
const MAX_SESSIONS: usize = 64;
const NANOS_PER_SECOND: u64 = 1_000_000_000;
const SNAPSHOT_LOCK_WAIT: Duration = Duration::from_secs(2);
const SNAPSHOT_LOCK_RETRY: Duration = Duration::from_millis(10);

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Window {
    FiveHour,
    SevenDay,
}

impl Window {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::FiveHour => "five_hour",
            Self::SevenDay => "seven_day",
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Sample {
    used_percentage: f64,
    resets_at: i64,
    observed_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_seen_at_ns: Option<u64>,
}

impl Sample {
    fn new(used_percentage: f64, resets_at: i64, now: Duration) -> Self {
        Self {
            used_percentage,
            resets_at,
            observed_at: now.as_secs(),
            last_seen_at_ns: Some(u64::try_from(now.as_nanos()).unwrap_or(u64::MAX)),
        }
    }

    fn last_seen_ns(&self) -> u64 {
        self.last_seen_at_ns
            .unwrap_or_else(|| self.observed_at.saturating_mul(NANOS_PER_SECOND))
    }

    pub(super) fn from_utilization(window: Window, value: &Value, now: Duration) -> Option<Self> {
        let fraction = value["utilization"].as_f64()?;
        if !(0.0..=1.0).contains(&fraction) {
            return None;
        }
        Self::from_stream_percentage(window, fraction * 100.0, value, now)
    }

    pub(super) fn from_rejection(window: Window, value: &Value, now: Duration) -> Option<Self> {
        Self::from_stream_percentage(window, 100.0, value, now)
    }

    fn from_stream_percentage(
        window: Window,
        used_percentage: f64,
        value: &Value,
        now: Duration,
    ) -> Option<Self> {
        let sample = Self::new(used_percentage, value["resetsAt"].as_i64()?, now);
        sample.row(window, now.as_secs(), STREAM_SOURCE)?;
        Some(sample)
    }

    fn row(&self, window: Window, now: u64, source: Surface) -> Option<QuotaRow> {
        let observed_at = if source == STREAM_SOURCE {
            self.last_seen_ns() / NANOS_PER_SECOND
        } else {
            self.observed_at
        };
        if observed_at == 0 || observed_at > now || u64::try_from(self.resets_at).ok()? <= now {
            return None;
        }
        Some(QuotaRow {
            scope: "claude_subscription".into(),
            window: Some(window.name().into()),
            percentage: Percentage::new(PercentageBasis::Used, self.used_percentage)?,
            reset_at: Evidence::observed(utc_timestamp(self.resets_at)?, source),
            exhausted: Evidence::not_reported(source),
            observed_at_unix: Some(observed_at),
        })
    }
}

pub(super) fn merge_sample(
    windows: &mut BTreeMap<Window, Sample>,
    window: Window,
    incoming: Sample,
) -> bool {
    let Some(prior) = windows.get_mut(&window) else {
        windows.insert(window, incoming);
        return true;
    };
    if incoming.last_seen_ns() < prior.last_seen_ns() {
        return false;
    }
    if incoming.resets_at == prior.resets_at && incoming.used_percentage == prior.used_percentage {
        // Keep the displayed age of an unchanged value, but still remember
        // its newer observation so a late writer cannot overwrite it.
        if incoming.last_seen_ns() > prior.last_seen_ns() {
            prior.last_seen_at_ns = incoming.last_seen_at_ns;
            return true;
        }
        return false;
    }
    *prior = incoming;
    true
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct SessionObservation {
    digest: String,
    api_duration_ms: u64,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    schema_version: u8,
    windows: BTreeMap<Window, Sample>,
    sessions: VecDeque<SessionObservation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    delegation: Option<AccountBinding>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    interactive_account: Option<AccountBinding>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct AccountBinding {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cli_version: Option<String>,
    salt: String,
    fingerprint: String,
}

impl AccountBinding {
    fn new(account: &Account, version: Option<&str>) -> io::Result<Self> {
        let mut random = [0u8; 16];
        getrandom::fill(&mut random)
            .map_err(|_| io::Error::other("could not initialize quota account binding"))?;
        let salt = hex::encode(random);
        Ok(Self {
            cli_version: version.map(str::to_owned),
            fingerprint: account.fingerprint(&salt),
            salt,
        })
    }

    fn matches(&self, account: &Account) -> bool {
        self.fingerprint == account.fingerprint(&self.salt)
    }
}

impl Snapshot {
    fn empty() -> Self {
        Self {
            schema_version: 1,
            windows: BTreeMap::new(),
            sessions: VecDeque::new(),
            delegation: None,
            interactive_account: None,
        }
    }

    fn has_observations(&self) -> bool {
        !self.windows.is_empty() || !self.sessions.is_empty()
    }

    fn observe(
        &mut self,
        session: SessionObservation,
        samples: impl IntoIterator<Item = (Window, Sample)>,
    ) -> bool {
        if let Some(index) = self
            .sessions
            .iter()
            .position(|prior| prior.digest == session.digest)
        {
            if self.sessions[index].api_duration_ms >= session.api_duration_ms {
                return false;
            }
            self.sessions.remove(index);
        }
        self.sessions.push_back(session);
        if self.sessions.len() > MAX_SESSIONS {
            self.sessions.pop_front();
        }
        self.merge(samples);
        true
    }

    /// Retain a newer window even if an older delegation finishes later.
    fn merge(&mut self, samples: impl IntoIterator<Item = (Window, Sample)>) -> bool {
        let mut changed = false;
        for (window, sample) in samples {
            changed |= merge_sample(&mut self.windows, window, sample);
        }
        changed
    }
}

/// Capture quota samples from one status-line callback. The command emits no
/// status-line text and persists selected fields, session digests and a salted
/// binding to the eligible local Claude account.
pub fn capture(path: &Path, input: impl Read) -> io::Result<()> {
    capture_at(path, input, storage::now_since_epoch(), || {
        claude::subscription_account(&mut SystemRunner::new())
    })
}

fn capture_at(
    path: &Path,
    input: impl Read,
    now: Duration,
    current_account: impl FnOnce() -> Option<Account>,
) -> io::Result<()> {
    let file = SnapshotFile::pin(path, None)?;
    let raw = bounded_read(input, MAX_INPUT)?;
    let payload: Value =
        storage::parse(&raw).map_err(|_| invalid("invalid Claude status-line JSON"))?;
    if !payload.is_object() {
        return Err(invalid("expected a Claude status-line JSON object"));
    }
    let Some(session_id) = payload["session_id"].as_str().filter(|value| {
        !value.is_empty() && value.len() <= 128 && value.bytes().all(|byte| byte.is_ascii_graphic())
    }) else {
        return Ok(());
    };
    let Some(api_duration_ms) = payload["cost"]["total_api_duration_ms"]
        .as_u64()
        .filter(|n| *n > 0)
    else {
        return Ok(());
    };
    let samples = [Window::FiveHour, Window::SevenDay]
        .into_iter()
        .filter_map(|window| {
            let value = &payload["rate_limits"][window.name()];
            let sample = Sample::new(
                value["used_percentage"].as_f64()?,
                value["resets_at"].as_i64()?,
                now,
            );
            sample.row(window, now.as_secs(), SOURCE)?;
            Some((window, sample))
        })
        .collect::<Vec<_>>();
    if samples.is_empty() {
        return Ok(());
    }
    let Some(account) = current_account() else {
        return Ok(());
    };

    let session = SessionObservation {
        digest: storage::hash(session_id.as_bytes()),
        api_duration_ms,
    };
    update(&file, |snapshot| {
        if snapshot.delegation.is_some() {
            return Err(invalid(
                "interactive capture needs a separate snapshot path",
            ));
        }
        match &snapshot.interactive_account {
            Some(binding) if !binding.matches(&account) => {
                return Err(invalid(
                    "Claude quota snapshot belongs to a different account; use a separate path",
                ));
            }
            None if snapshot.has_observations() => {
                return Err(invalid(
                    "Claude quota snapshot has no account binding; use a new path",
                ));
            }
            None => snapshot.interactive_account = Some(AccountBinding::new(&account, None)?),
            Some(_) => {}
        }
        Ok(snapshot.observe(session, samples))
    })
}

pub(super) fn capture_delegation(
    file: &SnapshotFile,
    account: &Account,
    version: &str,
    samples: BTreeMap<Window, Sample>,
) -> io::Result<()> {
    if samples.is_empty() {
        return Ok(());
    }
    // The stream validates samples when acquired. Merge them even after their
    // reset passes so a superseded reading cannot remain visible or reappear.
    update(file, |snapshot| {
        check_stream_account(snapshot, account)?;
        if snapshot.delegation.is_none() {
            snapshot.delegation = Some(AccountBinding::new(account, Some(version))?);
        }
        let changed = snapshot.merge(samples);
        if changed && let Some(binding) = &mut snapshot.delegation {
            binding.cli_version = Some(version.into());
        }
        Ok(changed)
    })
}

pub(super) fn check_stream_target(file: &SnapshotFile, account: &Account) -> io::Result<()> {
    if let Some(snapshot) = load(file)? {
        check_stream_account(&snapshot, account)?;
    }
    Ok(())
}

pub(super) fn stream_delay(
    file: &SnapshotFile,
    account: &Account,
    interval: Duration,
    now: Duration,
) -> io::Result<Duration> {
    let Some(snapshot) = load(file)? else {
        return Ok(Duration::ZERO);
    };
    check_stream_account(&snapshot, account)?;
    let delay = snapshot
        .windows
        .values()
        .map(|sample| {
            let recent = Duration::from_nanos(sample.last_seen_ns()).saturating_add(interval);
            recent.saturating_sub(now).max(sample.exhausted_delay(now))
        })
        .max()
        .unwrap_or_default();
    Ok(delay)
}

impl Sample {
    pub(super) fn exhausted_delay(&self, now: Duration) -> Duration {
        if self.used_percentage >= 100.0 {
            Duration::from_secs(self.resets_at.try_into().unwrap_or_default()).saturating_sub(now)
        } else {
            Duration::ZERO
        }
    }
}

fn check_stream_account(snapshot: &Snapshot, account: &Account) -> io::Result<()> {
    match &snapshot.delegation {
        Some(binding) if !binding.matches(account) => Err(invalid(
            "Claude quota snapshot belongs to a different account",
        )),
        None if snapshot.interactive_account.is_some() || snapshot.has_observations() => Err(
            invalid("Claude stream capture needs a separate snapshot path"),
        ),
        _ => Ok(()),
    }
}

fn update(
    file: &SnapshotFile,
    apply: impl FnOnce(&mut Snapshot) -> io::Result<bool>,
) -> io::Result<()> {
    let _lock = lock_snapshot(file.lock()?, Instant::now, thread::sleep)?;
    let mut snapshot = load(file)?.unwrap_or_else(Snapshot::empty);
    if apply(&mut snapshot)? {
        let mut bytes = serde_json::to_vec(&snapshot)?;
        bytes.push(b'\n');
        file.replace(&bytes)?;
    }
    Ok(())
}

fn lock_snapshot(
    file: File,
    now: impl Fn() -> Instant,
    mut wait: impl FnMut(Duration),
) -> io::Result<File> {
    let deadline = now() + SNAPSHOT_LOCK_WAIT;
    loop {
        match file.try_lock() {
            Ok(()) if now() < deadline => return Ok(file),
            // Dropping the owned descriptor releases a lock acquired after expiry.
            Ok(()) => break,
            Err(TryLockError::WouldBlock) => {}
            Err(TryLockError::Error(error)) => return Err(error),
        }
        let remaining = deadline.saturating_duration_since(now());
        if remaining.is_zero() {
            break;
        }
        wait(remaining.min(SNAPSHOT_LOCK_RETRY));
        if now() >= deadline {
            break;
        }
    }
    Err(io::Error::new(
        io::ErrorKind::WouldBlock,
        "Claude quota snapshot busy",
    ))
}

pub(super) fn quota(file: &SnapshotFile, account: Option<&Account>) -> Evidence<Vec<QuotaRow>> {
    let Ok(snapshot) = load(file) else {
        return Evidence::unavailable(Reason::InvalidResponse, SOURCE);
    };
    let Some(snapshot) = snapshot else {
        return Evidence::not_reported(SOURCE);
    };
    let (source, binding) = if let Some(binding) = &snapshot.delegation {
        (STREAM_SOURCE, binding)
    } else if let Some(binding) = &snapshot.interactive_account {
        (SOURCE, binding)
    } else {
        return Evidence::not_reported(SOURCE);
    };
    if !account.is_some_and(|account| binding.matches(account)) {
        return Evidence::not_applicable(source);
    }
    let now = storage::now();
    let rows: Vec<_> = snapshot
        .windows
        .into_iter()
        .filter_map(|(window, sample)| sample.row(window, now, source))
        .collect();
    if rows.is_empty() {
        Evidence::not_reported(source)
    } else {
        Evidence::observed(rows, source)
    }
}

fn load(snapshot: &SnapshotFile) -> io::Result<Option<Snapshot>> {
    let file = match snapshot.read() {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let payload = bounded_read(file, MAX_SNAPSHOT)?;
    let snapshot: Snapshot =
        storage::parse(&payload).map_err(|_| invalid("invalid Claude quota snapshot"))?;
    if snapshot.schema_version != 1
        || snapshot.sessions.len() > MAX_SESSIONS
        || (snapshot.interactive_account.is_some() && snapshot.delegation.is_some())
    {
        return Err(invalid("unrecognized Claude quota snapshot"));
    }
    Ok(Some(snapshot))
}

fn bounded_read(input: impl Read, limit: u64) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    input.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(invalid("Claude quota input exceeds size limit"));
    }
    Ok(bytes)
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::{
        cell::Cell,
        fs::Permissions,
        os::unix::fs::{MetadataExt, PermissionsExt},
    };

    const NOW: u64 = 1_900_000_000;

    fn private_tempdir() -> tempfile::TempDir {
        tempfile::Builder::new()
            .permissions(Permissions::from_mode(0o700))
            .tempdir()
            .unwrap()
    }

    #[test]
    fn snapshot_lock_waits_for_a_slow_writer() {
        let directory = private_tempdir();
        let path = directory.path().canonicalize().unwrap().join("quota.json");
        let snapshot = SnapshotFile::pin(&path, None).unwrap();
        let mut holder = Some(snapshot.lock().unwrap());
        holder.as_ref().unwrap().lock().unwrap();
        let started = Instant::now();
        let clock = Cell::new(started);
        let acquired = lock_snapshot(
            snapshot.lock().unwrap(),
            || clock.get(),
            |_| {
                // The waiter is called only after a real WouldBlock from try_lock.
                drop(holder.take().expect("one contended attempt"));
                clock.set(started + Duration::from_millis(450));
            },
        )
        .unwrap();
        assert!(holder.is_none());
        let other = snapshot.lock().unwrap();
        assert!(matches!(other.try_lock(), Err(TryLockError::WouldBlock)));
        drop(acquired);
        other.try_lock().unwrap();
    }

    #[test]
    fn snapshot_lock_rejects_a_retry_after_the_deadline_even_if_released() {
        let directory = private_tempdir();
        let path = directory.path().canonicalize().unwrap().join("quota.json");
        let snapshot = SnapshotFile::pin(&path, None).unwrap();
        let mut holder = Some(snapshot.lock().unwrap());
        holder.as_ref().unwrap().lock().unwrap();
        let started = Instant::now();
        let clock = Cell::new(started);
        let error = lock_snapshot(
            snapshot.lock().unwrap(),
            || clock.get(),
            |_| {
                clock.set(started + SNAPSHOT_LOCK_WAIT + Duration::from_millis(1));
                drop(holder.take().expect("one contended attempt"));
            },
        )
        .unwrap_err();
        assert!(holder.is_none());
        assert_eq!(error.kind(), io::ErrorKind::WouldBlock);
        snapshot.lock().unwrap().try_lock().unwrap();
    }

    fn capture_at_second(path: &Path, input: impl Read, seconds: u64) -> io::Result<()> {
        capture_at(path, input, Duration::from_secs(seconds), fixture_account)
    }

    fn fixture_account() -> Option<Account> {
        claude::account_from_payload(&json!({
            "email": "account-private-sentinel@example.invalid",
            "orgId": "org-private-sentinel",
        }))
    }

    fn payload(duration: u64, used: f64) -> Vec<u8> {
        serde_json::to_vec(&json!({
            "session_id": "session-private-sentinel",
            "transcript_path": "/private-transcript",
            "cost": {"total_api_duration_ms":duration},
            "rate_limits": {
                "five_hour":{"used_percentage":used, "resets_at":NOW+500},
                "seven_day":{"used_percentage":0, "resets_at":NOW+1000},
                "spend_limit":{"secret":"ignore"}
            }
        }))
        .unwrap()
    }

    #[test]
    fn redraws_keep_observation_time_and_windows_expire_independently() {
        let directory = private_tempdir();
        let path = directory.path().canonicalize().unwrap().join("quota.json");
        capture_at_second(&path, payload(20, 9.0).as_slice(), NOW).unwrap();
        capture_at_second(&path, payload(20, 8.0).as_slice(), NOW + 1).unwrap();
        capture_at_second(&path, payload(21, 9.0).as_slice(), NOW + 2).unwrap();
        let snapshot = load(&SnapshotFile::pin(&path, None).unwrap())
            .unwrap()
            .unwrap();
        assert_eq!(snapshot.windows[&Window::FiveHour].used_percentage, 9.0);
        assert_eq!(snapshot.windows[&Window::FiveHour].observed_at, NOW);
        assert_eq!(snapshot.windows[&Window::SevenDay].used_percentage, 0.0);
        assert!(
            snapshot.windows[&Window::FiveHour]
                .row(Window::FiveHour, NOW + 500, SOURCE)
                .is_none()
        );
        assert!(
            snapshot.windows[&Window::SevenDay]
                .row(Window::SevenDay, NOW + 500, SOURCE)
                .is_some()
        );
        let saved = std::fs::read_to_string(&path).unwrap();
        for private in [
            "private-sentinel",
            "/private-transcript",
            "spend_limit",
            "secret",
        ] {
            assert!(!saved.contains(private));
        }
        assert_eq!(std::fs::metadata(&path).unwrap().mode() & 0o777, 0o600);
    }

    #[test]
    fn an_older_observation_cannot_replace_a_newer_window() {
        let sample = |used_percentage, observed_at| Sample {
            used_percentage,
            observed_at,
            resets_at: (NOW + 500) as i64,
            last_seen_at_ns: None,
        };
        let mut snapshot = Snapshot::empty();
        assert!(snapshot.merge([(Window::FiveHour, sample(12.0, NOW + 10))]));
        assert!(snapshot.merge([
            (Window::FiveHour, sample(9.0, NOW)),
            (Window::SevenDay, sample(4.0, NOW)),
        ]));
        assert_eq!(snapshot.windows[&Window::FiveHour].used_percentage, 12.0);
        assert_eq!(snapshot.windows[&Window::SevenDay].observed_at, NOW);
    }

    #[test]
    fn same_second_interactive_updates_keep_the_changed_value() {
        let directory = private_tempdir();
        let path = directory.path().canonicalize().unwrap().join("quota.json");
        capture_at_second(&path, payload(20, 20.0).as_slice(), NOW).unwrap();
        capture_at(
            &path,
            payload(21, 21.0).as_slice(),
            Duration::new(NOW, 20),
            fixture_account,
        )
        .unwrap();
        let snapshot = load(&SnapshotFile::pin(&path, None).unwrap())
            .unwrap()
            .unwrap();
        assert_eq!(snapshot.windows[&Window::FiveHour].used_percentage, 21.0);
        assert_eq!(snapshot.windows[&Window::FiveHour].observed_at, NOW);
    }

    #[test]
    fn same_second_delegate_samples_are_ordered_by_acquisition() {
        let sample = |used, nanos| Sample::new(used, (NOW + 500) as i64, Duration::new(NOW, nanos));
        let mut snapshot = Snapshot::empty();
        assert!(snapshot.merge([(Window::FiveHour, sample(20.0, 10))]));
        assert!(snapshot.merge([(Window::FiveHour, sample(21.0, 30))]));
        assert!(!snapshot.merge([(Window::FiveHour, sample(22.0, 20))]));
        assert!(snapshot.merge([(Window::FiveHour, sample(21.0, 50))]));
        assert!(!snapshot.merge([(Window::FiveHour, sample(22.0, 40))]));
        assert_eq!(snapshot.windows[&Window::FiveHour].used_percentage, 21.0);
    }

    #[test]
    fn a_newer_sample_can_correct_the_reset_to_an_earlier_time() {
        let window = Window::FiveHour;
        let reset = NOW + 100;
        let sample = |used, resets_at, observed_at| {
            Sample::new(used, resets_at as i64, Duration::from_secs(observed_at))
        };
        let mut snapshot = Snapshot::empty();
        assert!(snapshot.merge([(window, sample(22.0, reset + 100, NOW))]));
        assert!(snapshot.merge([(window, sample(45.0, reset, NOW + 2))]));
        assert!(!snapshot.merge([(window, sample(11.0, reset + 100, NOW + 1))]));
        let saved = &snapshot.windows[&window];
        for source in [SOURCE, STREAM_SOURCE] {
            assert_eq!(
                saved
                    .row(window, reset - 1, source)
                    .unwrap()
                    .percentage
                    .value,
                45.0
            );
            assert!(saved.row(window, reset, source).is_none());
        }
    }

    #[test]
    fn a_fresh_delegate_reading_updates_age_even_when_usage_is_unchanged() {
        let mut snapshot = Snapshot::empty();
        let sample = |now| Sample::new(3.0, (NOW + 500) as i64, Duration::from_secs(now));
        snapshot.merge([(Window::SevenDay, sample(NOW))]);
        snapshot.merge([(Window::SevenDay, sample(NOW + 2))]);
        let saved = &snapshot.windows[&Window::SevenDay];
        assert_eq!(saved.observed_at, NOW);
        let quota = saved.row(Window::SevenDay, NOW + 2, STREAM_SOURCE).unwrap();
        assert_eq!(quota.observed_at_unix, Some(NOW + 2));
        assert_eq!(quota.percentage.value, 3.0);
    }

    #[test]
    fn absent_windows_before_first_response_and_expired_samples_do_not_write() {
        let directory = private_tempdir();
        let path = directory.path().canonicalize().unwrap().join("quota.json");
        capture_at_second(&path, payload(0, 1.0).as_slice(), NOW).unwrap();
        capture_at_second(&path, payload(10, 1.0).as_slice(), NOW + 1000).unwrap();
        assert!(!path.exists());
        assert!(capture_at_second(&path, b"not JSON".as_slice(), NOW).is_err());
    }

    #[test]
    fn capture_and_reader_refuse_symlinked_snapshots() {
        let directory = private_tempdir();
        let sentinel = directory.path().canonicalize().unwrap().join("sentinel");
        let path = directory.path().canonicalize().unwrap().join("quota.json");
        std::fs::write(&sentinel, b"untouched").unwrap();
        std::os::unix::fs::symlink(&sentinel, &path).unwrap();
        assert!(capture_at_second(&path, payload(10, 1.0).as_slice(), NOW).is_err());
        assert!(matches!(
            quota(&SnapshotFile::pin(&path, None).unwrap(), None),
            Evidence::Unavailable { .. }
        ));
        assert_eq!(std::fs::read(&sentinel).unwrap(), b"untouched");
    }
}
