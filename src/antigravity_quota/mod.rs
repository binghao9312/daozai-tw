//! 透過已連線的官方 CLI 取得用量，複用島仔的 AI Usage 面板。
//! 斜線指令由 CLI 本機處理，不送出對話、不消耗額度；萬一被當成對話送出，會停止查詢直到 agy 更新或使用者重新連線。
//! 未登入立刻停止自動查詢，直到使用者手動重新整理（避免在背景重複開啟登入頁）。
//! `/usage` 逾時或無法判讀先隔 30 分鐘再試一次，連續第二次仍失敗才停查；版本核對失敗不停查。
//! 每次查詢失敗在 `diagnostics/antigravity.log` 記一行分類與耗時，不記 agy 的輸出。
use std::path::{Path, PathBuf};

#[cfg(windows)]
mod cli;
#[cfg(any(windows, test))]
mod parse;

pub(crate) const INSTALL_URL: &str = "https://antigravity.google/docs/getting-started?tab=cli";
pub(crate) const CLI_MISSING: &str = "請先安裝 Antigravity CLI";
pub(crate) const CLI_OLD: &str = "請更新 Antigravity CLI 後再連線";
pub(crate) const CLI_UNTRUSTED: &str = "無法驗證 Antigravity CLI 的 Google 簽章，請從官網重新安裝";
pub(crate) const SLASH_DISABLED: &str = "請在 Antigravity CLI 啟用斜線指令後重新整理";
#[cfg(any(windows, test))]
const TRIPPED: &str =
    "agy 把斜線指令當成一般對話處理，已停止查詢以免消耗額度；請更新 agy 後重新連線";
const PAUSED_HINT: &str = "已暫停自動查詢，請確認 agy 已登入後手動重新整理";
const RETRY_HINT: &str = "30 分鐘後自動再試";
const TIMEOUT: &str = "Antigravity 用量查詢逾時";
const UNREADABLE: &str = "無法判讀 Antigravity 查詢結果";
const RATE_LIMITED: &str = "Antigravity 用量查詢暫時受限";
const NETWORK: &str = "無法連線 Antigravity 服務，請檢查網路";
const INVALID_REPORT: &str = "Antigravity CLI 未返回有效的用量報告";
const VERSION_TIMEOUT: &str = "Antigravity CLI 版本核對逾時，稍後自動再試";
const VERSION_UNREADABLE: &str = "無法讀取 Antigravity CLI 版本，稍後自動再試";

/// 暫時性失敗的簡短原因；`None` 代表需要使用者處理（未登入、模式或 CLI 改變、設定問題等）。
///
/// 只有暫時性失敗可以保留上次讀到的數字：CLI 的報告不含帳號 ID，登入狀態可能已經改變時，舊數字會誤導。
pub(crate) fn transient_reason(message: &str) -> Option<&'static str> {
    [
        (TIMEOUT, "查詢逾時"),
        (UNREADABLE, "無法判讀"),
        (INVALID_REPORT, "無法判讀"),
        (NETWORK, "網路異常"),
        (RATE_LIMITED, "查詢受限"),
        (VERSION_TIMEOUT, "版本核對逾時"),
        (VERSION_UNREADABLE, "版本核對失敗"),
    ]
    .into_iter()
    .find(|(prefix, _)| message.starts_with(prefix))
    .map(|(_, short)| short)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Mode {
    Workspace,
    WorkspaceDenied,
    Enterprise,
    Cloud,
    ApiKey,
}

impl Mode {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Workspace => "Workspace 暫無可讀取用量",
            Self::WorkspaceDenied => "組織未開放存取",
            Self::Enterprise => "企業共享用量",
            Self::Cloud => "Google Cloud 按量計費",
            Self::ApiKey => "API Key 模式",
        }
    }

    pub(crate) fn url(self) -> Option<&'static str> {
        match self {
            Self::Workspace | Self::WorkspaceDenied => {
                Some("https://antigravity.google/docs/workspace")
            }
            Self::Enterprise => Some("https://console.cloud.google.com/gemini-enterprise"),
            Self::Cloud => Some("https://console.cloud.google.com/billing"),
            Self::ApiKey => Some("https://aistudio.google.com/usage"),
        }
    }
}

#[cfg(windows)]
fn lock_official_cli(exe: &Path) -> Option<std::fs::File> {
    crate::messenger::trust::lock_signed_executable(exe, |publisher| {
        publisher.eq_ignore_ascii_case("Google LLC")
    })
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct UnavailableWindow {
    pub label: String,
    pub reset: Option<i64>,
    pub disabled: bool,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Details {
    pub credits: Option<f64>,
    #[serde(default)]
    pub credits_at: Option<i64>,
    pub unavailable: Vec<UnavailableWindow>,
    pub mode: Option<Mode>,
}

#[cfg(windows)]
enum Failure {
    Message(String),
    Login,
    UnsupportedMode(Mode),
    Temporary(String),
    Consumed,
}

fn guard_path() -> PathBuf {
    crate::model::config_dir().join("antigravity-guard.json")
}

#[cfg(any(windows, test))]
fn stamp(agy: &Path) -> Option<String> {
    let modified = std::fs::metadata(agy)
        .ok()?
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?;
    Some(format!(
        "{}:{}",
        modified.as_secs(),
        modified.subsec_nanos()
    ))
}

/// 保護仍有效時返回提示：同一個 agy 且執行檔沒有更新過。agy 更新後自動解除；記在檔案裡，重啟島仔也不會再次觸發。
#[cfg(any(windows, test))]
fn guarded(guard: &Path, agy: &Path) -> Option<String> {
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(guard).ok()?).ok()?;
    // 讀不到執行檔時間就無法確認是同一版 agy，不當作仍受保護（避免兩邊都是空值時誤判相同）。
    let current = stamp(agy)?;
    if v["agy"].as_str() == agy.to_str() && v["stamp"].as_str() == Some(current.as_str()) {
        return Some(TRIPPED.into());
    }
    clear_guard_at(guard);
    None
}

#[cfg(any(windows, test))]
fn trip_guard(guard: &Path, agy: &Path) {
    if let Some(parent) = guard.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = crate::model::atomic_write(
        guard,
        serde_json::json!({"agy": agy.to_str(), "stamp": stamp(agy)})
            .to_string()
            .as_bytes(),
    );
}

fn clear_guard_at(guard: &Path) {
    let _ = std::fs::remove_file(guard);
}

/// 使用者重新連線時解除先前的誤耗額度保護、停查與失敗次數。
pub(super) fn clear_guard() {
    clear_guard_at(&guard_path());
    let _ = std::fs::remove_file(pause_path());
    let _ = std::fs::remove_file(failures_path());
}

/// 停查的原因。停查記在檔案裡，和 agy 版本無關：重開島仔或 agy 更新都不會自動恢復，只有手動重新整理或重新連線才會。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PauseReason {
    Login,
    Timeout,
    Unknown,
}

impl PauseReason {
    fn key(self) -> &'static str {
        match self {
            Self::Login => "login",
            Self::Timeout => "timeout",
            Self::Unknown => "unknown",
        }
    }

    fn from_key(key: Option<&str>) -> Self {
        [Self::Login, Self::Timeout, Self::Unknown]
            .into_iter()
            .find(|reason| key == Some(reason.key()))
            .unwrap_or(Self::Unknown)
    }

    fn message(self) -> String {
        let reason = match self {
            Self::Login => "agy 未登入或登入已失效",
            Self::Timeout => TIMEOUT,
            Self::Unknown => UNREADABLE,
        };
        format!("{reason}，{PAUSED_HINT}")
    }
}

fn pause_path() -> PathBuf {
    crate::model::config_dir().join("antigravity-paused.json")
}

/// 停查仍有效時返回提示。檔案存在但內容讀不懂時也當成停查，寧可多停一次，也不要在背景重複開登入頁。
#[cfg(any(windows, test))]
fn paused(pause: &Path) -> Option<String> {
    let bytes = match std::fs::read(pause) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
        Err(_) => return Some(PauseReason::Unknown.message()),
    };
    let value = serde_json::from_slice::<serde_json::Value>(&bytes).unwrap_or_default();
    Some(PauseReason::from_key(value["reason"].as_str()).message())
}

/// 停止自動查詢，回傳要顯示在額度欄的提示（不設重試間隔，手動重新整理不會被擋）。
#[cfg(any(windows, test))]
fn pause_at(pause: &Path, reason: PauseReason) -> (String, u64) {
    if let Some(parent) = pause.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = crate::model::atomic_write(
        pause,
        serde_json::json!({"reason": reason.key(), "at": chrono::Utc::now().timestamp()})
            .to_string()
            .as_bytes(),
    );
    (reason.message(), 0)
}

fn failures_path() -> PathBuf {
    crate::model::config_dir().join("antigravity-failures.json")
}

/// `/usage` 連續逾時或無法判讀的紀錄。寫在檔案裡，重開島仔後次數與重試時間都還在。
#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
struct Failures {
    count: u32,
    /// 到這個時間（Unix 秒）之前不自動重試。
    retry_at: i64,
}

fn read_failures(path: &Path) -> (Failures, Option<PauseReason>) {
    let none = Failures {
        count: 0,
        retry_at: 0,
    };
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return (none, None),
        Err(_) => return (Failures { count: 1, ..none }, None),
    };
    // 檔案在但讀不懂時當成已失敗一次，下一次失敗就停查。
    let value = serde_json::from_slice::<serde_json::Value>(&bytes).unwrap_or_default();
    let failures =
        serde_json::from_value(value.clone()).unwrap_or(Failures { count: 1, ..none });
    let reason = value["reason"]
        .as_str()
        .map(|key| PauseReason::from_key(Some(key)));
    (failures, reason)
}

fn write_failures(path: &Path, failures: Failures, reason: PauseReason) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    crate::model::atomic_write(
        path,
        serde_json::json!({"count": failures.count, "retry_at": failures.retry_at, "reason": reason.key()})
            .to_string()
            .as_bytes(),
    )
}

/// `/usage` 逾時後的重試間隔（秒），`/credits` 逾時也用同樣的間隔。
const TIMEOUT_RETRY: u64 = 1800;

/// 第一次失敗後還在等重試時返回提示。系統時間往回調時不會因此無限期等下去。
#[cfg(any(windows, test))]
fn waiting(path: &Path, now: i64) -> Option<String> {
    let (failures, reason) = read_failures(path);
    let left = failures.retry_at.saturating_sub(now);
    (left > 0 && left <= TIMEOUT_RETRY as i64).then(|| {
        let reason = reason.unwrap_or(PauseReason::Unknown);
        retry_message(reason)
    })
}

#[cfg(any(windows, test))]
fn retry_message(reason: PauseReason) -> String {
    let what = match reason {
        PauseReason::Timeout => TIMEOUT,
        _ => UNREADABLE,
    };
    format!("{what}，{RETRY_HINT}")
}

/// 解除停查時連失敗次數一起歸零；還沒停查時只取消等待，次數保留，下一次仍失敗就停查。
fn resume_at(pause: &Path, failures: &Path) {
    if std::fs::remove_file(pause).is_ok() {
        let _ = std::fs::remove_file(failures);
        return;
    }
    let (mut state, reason) = read_failures(failures);
    if state.retry_at != 0 {
        state.retry_at = 0;
        let _ = write_failures(failures, state, reason.unwrap_or(PauseReason::Unknown));
    }
}

/// 使用者手動重新整理時恢復自動查詢。
pub(super) fn resume() {
    resume_at(&pause_path(), &failures_path());
}

/// 查詢用到的狀態檔與診斷日誌目錄；測試時指向暫存目錄。
#[cfg(any(windows, test))]
struct Files {
    guard: PathBuf,
    pause: PathBuf,
    failures: PathBuf,
    log_dir: PathBuf,
}

#[cfg(any(windows, test))]
impl Files {
    fn current() -> Self {
        Self {
            guard: guard_path(),
            pause: pause_path(),
            failures: failures_path(),
            log_dir: crate::model::config_dir().join("diagnostics"),
        }
    }

    /// 自動查詢前的檢查：誤耗額度保護、停查或等待重試仍有效時，不啟動 agy，直接回傳提示。
    fn blocked(&self, agy: &Path, now: i64) -> Option<String> {
        guarded(&self.guard, agy)
            .or_else(|| paused(&self.pause))
            .or_else(|| waiting(&self.failures, now))
    }

    /// `/usage` 逾時或無法判讀：第一次隔 30 分鐘再試，連續第二次停查。
    ///
    /// 回傳的重試間隔是 0（由檔案控制等待時間），手動重新整理不會被擋；只有紀錄寫不進檔案時才改用記憶體中的退避。
    fn usage_failed(&self, reason: PauseReason) -> (String, u64) {
        let (previous, _) = read_failures(&self.failures);
        let failures = Failures {
            count: previous.count.saturating_add(1),
            retry_at: chrono::Utc::now().timestamp() + TIMEOUT_RETRY as i64,
        };
        let written = write_failures(&self.failures, failures, reason);
        if failures.count >= 2 {
            return pause_at(&self.pause, reason);
        }
        let wait = if written.is_ok() { 0 } else { TIMEOUT_RETRY };
        (retry_message(reason), wait)
    }

    /// 記一行失敗紀錄。只寫固定的分類與階段、耗時和結束碼，不寫 agy 的輸出或任何帳號資料。
    fn record(&self, stage: &str, kind: &str, started: std::time::Instant) {
        #[cfg(windows)]
        let code = cli::last_exit_code();
        #[cfg(not(windows))]
        let code: Option<u32> = None;
        let line = format!(
            "{} stage={stage} kind={kind} ms={} exit={}",
            chrono::Utc::now().timestamp(),
            started.elapsed().as_millis(),
            code.map_or_else(|| "-".into(), |code| code.to_string()),
        );
        crate::resources::append_log(&self.log_dir, "antigravity.log", &line);
    }
}

/// 診斷紀錄用的失敗分類。
#[cfg(windows)]
fn kind(failure: &Failure) -> &'static str {
    match failure {
        Failure::Login => "login",
        Failure::Consumed => "consumed",
        Failure::UnsupportedMode(_) => "unsupported_mode",
        Failure::Message(_) => "cli",
        Failure::Temporary(error) if error == TIMEOUT => "timeout",
        Failure::Temporary(error) if error == NETWORK => "network",
        Failure::Temporary(error) if error == RATE_LIMITED => "rate_limited",
        Failure::Temporary(_) => "unreadable",
    }
}

pub(super) fn discover() -> Option<PathBuf> {
    #[cfg(windows)]
    return cli::discover();
    #[cfg(not(windows))]
    None
}

/// `/credits` 逾時後，到這個時間（Unix 秒）之前只查 `/usage`，不再每次輪詢都重跑 `/credits`。
#[cfg(windows)]
static CREDITS_RETRY_AT: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);

pub(super) fn fetch(source: &Path) -> Result<super::Snapshot, (String, u64)> {
    #[cfg(windows)]
    {
        let exe = discover().ok_or((CLI_MISSING.into(), 0))?;
        let exe = exe.canonicalize().map_err(|_| (CLI_MISSING.into(), 0))?;
        // v0.6.77 存的是 canonicalize 後的長路徑（\\?\C:\...），新版存一般路徑；兩邊都正規化後再比對，升級後不必重新連線。
        if source.canonicalize().ok().as_deref() != Some(exe.as_path()) {
            return Err(("Antigravity CLI 位置已變化，請重新連線".into(), 0));
        }
        let files = Files::current();
        if let Some(message) = files.blocked(&exe, chrono::Utc::now().timestamp()) {
            return Err((message, 0));
        }
        let _verified_file = lock_official_cli(&exe).ok_or((CLI_UNTRUSTED.into(), 0))?;
        query(
            &files,
            &exe,
            || cli::preflight(&exe),
            |credits| cli::report(&exe, credits),
        )
    }
    #[cfg(not(windows))]
    {
        let _ = source;
        Err((CLI_MISSING.into(), 0))
    }
}

/// 實際查詢一輪：先核對再查 `/usage`，成功才接著查 `/credits`。
///
/// agy 以隱藏主控台執行，登入失效時可能在背景開啟 Google 登入頁；因此確認未登入就立刻停查。
/// `/usage` 逾時或無法判讀可能只是電腦忙，連續兩次才停查（見 [`Files::usage_failed`]）。
/// `--version` 不會開登入頁，逾時或讀取失敗照一般輪詢間隔重試。
#[cfg(windows)]
fn query(
    files: &Files,
    exe: &Path,
    preflight: impl FnOnce() -> Result<(), Failure>,
    mut report: impl FnMut(bool) -> Result<serde_json::Value, Failure>,
) -> Result<super::Snapshot, (String, u64)> {
    use std::time::Instant;
    let mut snapshot = super::Snapshot {
        plan: "當前 CLI 帳號".into(),
        ..Default::default()
    };
    // 版本與斜線指令設定每次輪詢只核對一次，/usage 和 /credits 共用。
    let started = Instant::now();
    if let Err(failure) = preflight() {
        files.record("version", kind(&failure), started);
        return Err(match failure {
            Failure::Temporary(error) if error == TIMEOUT => (VERSION_TIMEOUT.into(), 0),
            Failure::Message(error) => (error, 0),
            Failure::Login => pause_at(&files.pause, PauseReason::Login),
            Failure::Consumed => {
                trip_guard(&files.guard, exe);
                (TRIPPED.into(), 0)
            }
            Failure::Temporary(_) | Failure::UnsupportedMode(_) => (VERSION_UNREADABLE.into(), 0),
        });
    }
    let started = Instant::now();
    let usage_report = report(false);
    snapshot.at = chrono::Utc::now().timestamp();
    let details = match usage_report {
        Ok(json) => {
            let usage = parse::usage(&json).map_err(|error| {
                files.record("usage", "unreadable", started);
                (error, 60)
            })?;
            // 成功一次，連續失敗次數歸零。
            let _ = std::fs::remove_file(&files.failures);
            snapshot.windows = usage.windows;
            // 兩個報告都不含帳號 ID，單獨記錄積分的查詢時間，不將其視為同一時刻的讀數。
            use std::sync::atomic::Ordering;
            let now = chrono::Utc::now().timestamp();
            let credits = if CREDITS_RETRY_AT.load(Ordering::Relaxed) > now {
                None
            } else {
                let started = Instant::now();
                let result = report(true);
                if let Err(failure) = &result {
                    files.record("credits", kind(failure), started);
                }
                match result {
                    Ok(json) => parse::credits(&json),
                    Err(Failure::Consumed) => {
                        trip_guard(&files.guard, exe);
                        return Err((TRIPPED.into(), 0));
                    }
                    Err(Failure::Login) => {
                        return Err(pause_at(&files.pause, PauseReason::Login))
                    }
                    Err(Failure::UnsupportedMode(_)) => {
                        return Err(("CLI 登入狀態已變化，請確認當前帳號後重新整理".into(), 0))
                    }
                    // /usage 剛成功，代表仍在登入狀態；/credits 逾時可能是指令被當成對話還在跑，30 分鐘內不再查積分。
                    Err(Failure::Temporary(error)) if error == TIMEOUT => {
                        CREDITS_RETRY_AT.store(now + TIMEOUT_RETRY as i64, Ordering::Relaxed);
                        None
                    }
                    Err(_) => None,
                }
            };
            Details {
                credits,
                credits_at: credits.map(|_| chrono::Utc::now().timestamp()),
                unavailable: usage.unavailable,
                mode: None,
            }
        }
        Err(Failure::UnsupportedMode(mode)) => {
            let _ = std::fs::remove_file(&files.failures);
            Details {
                mode: Some(mode),
                ..Default::default()
            }
        }
        Err(failure) => {
            files.record("usage", kind(&failure), started);
            return Err(match failure {
                Failure::Consumed => {
                    trip_guard(&files.guard, exe);
                    (TRIPPED.into(), 0)
                }
                Failure::Message(error) => (error, 0),
                Failure::Login => pause_at(&files.pause, PauseReason::Login),
                Failure::Temporary(error) if error == TIMEOUT => {
                    files.usage_failed(PauseReason::Timeout)
                }
                // 明確是斷網或限流照原本的間隔重試，不計入失敗次數。
                Failure::Temporary(error) if error == NETWORK || error == RATE_LIMITED => {
                    (error, 60)
                }
                Failure::Temporary(_) | Failure::UnsupportedMode(_) => {
                    files.usage_failed(PauseReason::Unknown)
                }
            });
        }
    };
    snapshot.antigravity = Some(details);
    Ok(snapshot)
}

#[cfg(test)]
pub(crate) fn parse_test(v: &serde_json::Value) -> Result<super::Snapshot, String> {
    let usage = parse::usage(v)?;
    Ok(super::Snapshot {
        plan: "當前 CLI 帳號".into(),
        windows: usage.windows,
        antigravity: Some(Details {
            unavailable: usage.unavailable,
            ..Default::default()
        }),
        ..Default::default()
    })
}

pub(crate) struct Group<'a> {
    pub name: &'a str,
    pub windows: Vec<&'a crate::quota::Window>,
}

fn group_name(label: &str) -> &str {
    if label.starts_with("Gemini ") {
        "Gemini"
    } else if label.starts_with("Claude/GPT ") || label.starts_with("Claude / GPT ") {
        "Claude / GPT"
    } else if label.starts_with("Argon ") {
        "Argon"
    } else {
        label.split_once(" · ").map(|(head, _)| head).unwrap_or("")
    }
}

pub(crate) fn groups<'a>(snapshot: &'a crate::quota::Snapshot) -> Vec<Group<'a>> {
    let mut out: Vec<Group<'a>> = Vec::new();
    for w in snapshot.windows.iter().chain(snapshot.extra.iter()) {
        let name = group_name(&w.label);
        if let Some(group) = out.iter_mut().find(|g| g.name == name) {
            group.windows.push(w);
        } else {
            out.push(Group {
                name,
                windows: vec![w],
            });
        }
    }
    for group in &mut out {
        group.windows.sort_by_key(|w| w.seconds.unwrap_or(i64::MAX));
        group.windows.truncate(2);
    }
    out.sort_by_key(|g| match g.name {
        "Gemini" => 0,
        "Claude / GPT" => 1,
        "Argon" => 2,
        _ => 3,
    });
    out
}

pub(crate) fn select_groups(
    groups: &[Group<'_>],
    display: super::AntigravityDisplay,
) -> Vec<usize> {
    match display {
        super::AntigravityDisplay::Both => (0..groups.len()).collect(),
        super::AntigravityDisplay::Gemini => {
            vec![groups.iter().position(|g| g.name == "Gemini").unwrap_or(0)]
        }
        super::AntigravityDisplay::ClaudeGpt => vec![groups
            .iter()
            .position(|g| g.name == "Claude / GPT")
            .unwrap_or(0)],
    }
}

#[cfg(test)]
mod guard_tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn antigravity_guard_survives_restart_and_clears_after_agy_update() {
        let dir = std::env::temp_dir().join(format!("daozai-agy-guard-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let agy = dir.join("agy.exe");
        let guard = dir.join("guard.json");
        std::fs::write(&agy, b"v1").unwrap();
        assert!(guarded(&guard, &agy).is_none());
        trip_guard(&guard, &agy);
        assert!(
            guarded(&guard, &agy).is_some(),
            "同一版 agy 應持續停止查詢；記在檔案裡，重啟後也一樣"
        );
        let file = std::fs::File::options().write(true).open(&agy).unwrap();
        file.set_modified(std::time::SystemTime::now() + Duration::from_secs(5))
            .unwrap();
        drop(file);
        assert!(guarded(&guard, &agy).is_none(), "agy 更新後自動解除");
        assert!(!guard.exists());
        trip_guard(&guard, &agy);
        clear_guard_at(&guard);
        assert!(guarded(&guard, &agy).is_none(), "重新連線可手動解除");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn temp_case(name: &str) -> (Files, PathBuf, PathBuf) {
        let dir =
            std::env::temp_dir().join(format!("daozai-agy-pause-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let agy = dir.join("agy.exe");
        std::fs::write(&agy, b"v1").unwrap();
        let files = Files {
            guard: dir.join("guard.json"),
            pause: dir.join("paused.json"),
            failures: dir.join("failures.json"),
            log_dir: dir.join("diagnostics"),
        };
        (files, agy, dir)
    }

    fn now() -> i64 {
        chrono::Utc::now().timestamp()
    }

    #[test]
    fn pause_survives_restart_and_agy_update_until_manual_refresh() {
        let (files, agy, dir) = temp_case("restart");
        assert!(files.blocked(&agy, now()).is_none());
        let (message, wait) = pause_at(&files.pause, PauseReason::Login);
        assert_eq!(wait, 0, "停查不設重試間隔，手動重新整理不會被退避擋住");
        assert!(message.contains("已暫停自動查詢") && message.contains("手動重新整理"));
        assert!(transient_reason(&message).is_none(), "未登入要清掉舊數字");
        // 狀態只記在檔案裡：重開島仔後重新讀取，仍然停查。
        assert_eq!(files.blocked(&agy, now()), Some(message.clone()));
        // agy 更新會解除誤耗額度保護，但不能解除停查，否則登入失效時又會自動查一次。
        let file = std::fs::File::options().write(true).open(&agy).unwrap();
        file.set_modified(std::time::SystemTime::now() + Duration::from_secs(5))
            .unwrap();
        drop(file);
        assert_eq!(files.blocked(&agy, now()), Some(message));
        resume_at(&files.pause, &files.failures);
        assert!(files.blocked(&agy, now()).is_none(), "手動重新整理後恢復");
        std::fs::write(&files.pause, b"not json").unwrap();
        assert!(paused(&files.pause).is_some(), "內容讀不懂時仍當成停查");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn corrupt_failure_record_counts_as_one_failure() {
        let (files, _, dir) = temp_case("corrupt");
        std::fs::write(&files.failures, b"not json").unwrap();
        let (message, _) = files.usage_failed(PauseReason::Timeout);
        assert!(message.contains("已暫停自動查詢"), "{message}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(windows)]
    fn usage_report() -> serde_json::Value {
        serde_json::json!({
            "status": "SUCCESS",
            "num_turns": 0,
            "usage": { "total_tokens": 0 },
            "command": { "name": "usage", "data": { "groups": [] } }
        })
    }

    #[cfg(windows)]
    type Outcome = Result<crate::quota::Snapshot, (String, u64)>;

    /// 跑一輪查詢；`/credits` 一律回報無法讀取。回傳結果與是否查過 `/usage`、`/credits`。
    #[cfg(windows)]
    fn run_query(
        files: &Files,
        agy: &Path,
        preflight: Result<(), Failure>,
        usage: Result<serde_json::Value, Failure>,
    ) -> (Outcome, bool, bool) {
        let mut usage = Some(usage);
        let (mut usage_called, mut credits_called) = (false, false);
        let result = query(
            files,
            agy,
            || preflight,
            |credits| {
                if credits {
                    credits_called = true;
                    return Err(Failure::Temporary("unused".into()));
                }
                usage_called = true;
                usage.take().unwrap()
            },
        );
        (result, usage_called, credits_called)
    }

    #[cfg(windows)]
    fn fail(files: &Files, agy: &Path, failure: Failure) -> (String, u64) {
        let (result, _, credits_called) = run_query(files, agy, Ok(()), Err(failure));
        assert!(!credits_called, "/usage 失敗不應接著查 /credits");
        result.err().expect("應回報失敗")
    }

    #[cfg(windows)]
    #[test]
    fn version_check_failures_never_pause_or_count() {
        for (name, error, expected) in [
            ("version-timeout", TIMEOUT, VERSION_TIMEOUT),
            ("version-read", "無法讀取 Antigravity CLI 輸出", VERSION_UNREADABLE),
        ] {
            let (files, agy, dir) = temp_case(name);
            for _ in 0..3 {
                let (result, usage_called, _) = run_query(
                    &files,
                    &agy,
                    Err(Failure::Temporary(error.into())),
                    Ok(usage_report()),
                );
                assert_eq!(result.err(), Some((expected.to_string(), 0)));
                assert!(!usage_called);
                assert!(files.blocked(&agy, now()).is_none(), "{name} 不停查也不用等");
            }
            assert!(!files.failures.exists(), "版本核對不計入連續失敗");
            assert!(transient_reason(expected).is_some());
            std::fs::remove_dir_all(&dir).unwrap();
        }
    }

    #[cfg(windows)]
    #[test]
    fn first_usage_failure_retries_later_and_second_pauses() {
        for (name, error, reason) in [
            ("usage-timeout", TIMEOUT, "逾時"),
            ("usage-unknown", "暫未讀到 Antigravity 用量，請稍後重試", "無法判讀"),
        ] {
            let (files, agy, dir) = temp_case(name);
            let (first, wait) = fail(&files, &agy, Failure::Temporary(error.into()));
            assert!(first.contains(reason) && first.contains(RETRY_HINT), "{first}");
            assert_eq!(wait, 0, "等待時間記在檔案裡，手動重新整理不被擋");
            assert!(transient_reason(&first).is_some());
            assert!(!files.pause.exists(), "第一次不停查");
            // 重開島仔也一樣：30 分鐘內不啟動 agy，之後自動再試。
            let at = now();
            assert_eq!(files.blocked(&agy, at + 1700), Some(first.clone()));
            assert!(files.blocked(&agy, at + 1801).is_none());
            let (second, wait) = fail(&files, &agy, Failure::Temporary(error.into()));
            assert!(second.contains(reason) && second.contains("已暫停自動查詢"), "{second}");
            assert_eq!(wait, 0);
            assert!(transient_reason(&second).is_some(), "逾時停查仍保留舊數字");
            assert_eq!(files.blocked(&agy, at + 86_400), Some(second));
            // 解除停查後重新累計。
            resume_at(&files.pause, &files.failures);
            assert!(files.blocked(&agy, now()).is_none());
            let (again, _) = fail(&files, &agy, Failure::Temporary(error.into()));
            assert!(again.contains(RETRY_HINT), "{again}");
            std::fs::remove_dir_all(&dir).unwrap();
        }
    }

    #[cfg(windows)]
    #[test]
    fn manual_refresh_skips_the_wait_but_keeps_the_count() {
        let (files, agy, dir) = temp_case("manual");
        fail(&files, &agy, Failure::Temporary(TIMEOUT.into()));
        resume_at(&files.pause, &files.failures);
        assert!(files.blocked(&agy, now()).is_none(), "手動重新整理可以立刻再試");
        let (message, _) = fail(&files, &agy, Failure::Temporary(TIMEOUT.into()));
        assert!(message.contains("已暫停自動查詢"), "仍是連續第二次：{message}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn one_success_resets_the_failure_count() {
        let (files, agy, dir) = temp_case("reset");
        fail(&files, &agy, Failure::Temporary(TIMEOUT.into()));
        // 斷網、版本核對失敗夾在中間不算成功，次數不歸零。
        fail(&files, &agy, Failure::Temporary(NETWORK.into()));
        assert!(files.failures.exists());
        let (result, _, _) = run_query(&files, &agy, Ok(()), Ok(usage_report()));
        assert!(result.is_ok() && !files.failures.exists());
        let (message, _) = fail(&files, &agy, Failure::Temporary(TIMEOUT.into()));
        assert!(message.contains(RETRY_HINT), "{message}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn login_failure_pauses_immediately() {
        let (files, agy, dir) = temp_case("login");
        let (message, wait) = fail(&files, &agy, Failure::Login);
        assert!(message.contains("未登入") && message.contains("已暫停自動查詢"));
        assert_eq!(wait, 0);
        assert_eq!(files.blocked(&agy, now() + 86_400), Some(message));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn network_and_rate_limit_failures_keep_retrying_without_pause() {
        let (files, agy, dir) = temp_case("network");
        for error in [NETWORK, RATE_LIMITED, NETWORK] {
            let result = fail(&files, &agy, Failure::Temporary(error.into()));
            assert_eq!(result, (error.to_string(), 60));
            assert!(files.blocked(&agy, now()).is_none(), "能明確判斷，不停查");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn credits_login_failure_after_usage_succeeds_pauses() {
        let (files, agy, dir) = temp_case("credits");
        let result = query(
            &files,
            &agy,
            || Ok(()),
            |credits| {
                if credits {
                    Err(Failure::Login)
                } else {
                    Ok(usage_report())
                }
            },
        );
        assert!(result
            .err()
            .is_some_and(|(message, _)| message.contains("已暫停自動查詢")));
        assert!(paused(&files.pause).is_some());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn failures_are_logged_without_cli_output_or_account_data() {
        let (files, agy, dir) = temp_case("log");
        fail(
            &files,
            &agy,
            Failure::Temporary("secret@example.com token=abc".into()),
        );
        let text = std::fs::read_to_string(files.log_dir.join("antigravity.log")).unwrap();
        let fields: Vec<_> = text.trim().split(' ').collect();
        assert!(fields[0].parse::<i64>().is_ok(), "{text}");
        assert_eq!(&fields[1..3], ["stage=usage", "kind=unreadable"]);
        assert!(fields[3].starts_with("ms=") && fields[4] == "exit=-", "{text}");
        assert_eq!(fields.len(), 5);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
