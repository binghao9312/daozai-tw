//! 透過已連線的官方 CLI 取得用量，複用島仔的 AI Usage 面板。
//! 斜線指令由 CLI 本機處理，不送出對話、不消耗額度；萬一被當成對話送出，會停止查詢直到 agy 更新或使用者重新連線。
//! 未登入、逾時或無法判讀的失敗會停止自動查詢，直到使用者手動重新整理（避免在背景重複開啟登入頁）。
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

/// 使用者重新連線時解除先前的誤耗額度保護與停查。
pub(super) fn clear_guard() {
    clear_guard_at(&guard_path());
    resume();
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

    fn message(self) -> String {
        let reason = match self {
            Self::Login => "agy 未登入或登入已失效",
            Self::Timeout => "Antigravity 用量查詢逾時",
            Self::Unknown => "無法判讀 Antigravity 查詢結果",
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
    let reason = serde_json::from_slice::<serde_json::Value>(&bytes)
        .ok()
        .and_then(|v| v["reason"].as_str().map(str::to_owned));
    let reason = [
        PauseReason::Login,
        PauseReason::Timeout,
        PauseReason::Unknown,
    ]
    .into_iter()
    .find(|r| reason.as_deref() == Some(r.key()))
    .unwrap_or(PauseReason::Unknown);
    Some(reason.message())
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

fn resume_at(pause: &Path) {
    let _ = std::fs::remove_file(pause);
}

/// 使用者手動重新整理時恢復自動查詢。
pub(super) fn resume() {
    resume_at(&pause_path());
}

pub(super) fn discover() -> Option<PathBuf> {
    #[cfg(windows)]
    return cli::discover();
    #[cfg(not(windows))]
    None
}

/// 查詢逾時後的重試間隔（秒）。
#[cfg(windows)]
const TIMEOUT_RETRY: u64 = 1800;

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
        let (guard, pause) = (guard_path(), pause_path());
        if let Some(message) = blocked(&guard, &pause, &exe) {
            return Err((message, 0));
        }
        let _verified_file = lock_official_cli(&exe).ok_or((CLI_UNTRUSTED.into(), 0))?;
        query(
            &guard,
            &pause,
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

/// 自動查詢前的檢查：誤耗額度保護或停查仍有效時，不啟動 agy，直接回傳提示。
#[cfg(any(windows, test))]
fn blocked(guard: &Path, pause: &Path, agy: &Path) -> Option<String> {
    guarded(guard, agy).or_else(|| paused(pause))
}

/// 實際查詢一輪：先核對再查 `/usage`，成功才接著查 `/credits`。
///
/// agy 以隱藏主控台執行，登入失效時可能在背景開啟 Google 登入頁；因此未登入、逾時或無法判讀的失敗
/// 發生一次就停查（見 [`pause_at`]），登入頁最多開一次，不會每輪重複。
#[cfg(windows)]
fn query(
    guard: &Path,
    pause: &Path,
    exe: &Path,
    preflight: impl FnOnce() -> Result<(), Failure>,
    mut report: impl FnMut(bool) -> Result<serde_json::Value, Failure>,
) -> Result<super::Snapshot, (String, u64)> {
    let mut snapshot = super::Snapshot {
        plan: "當前 CLI 帳號".into(),
        ..Default::default()
    };
    // 版本與斜線指令設定每次輪詢只核對一次，/usage 和 /credits 共用。
    let usage_report = preflight().and_then(|()| report(false));
    snapshot.at = chrono::Utc::now().timestamp();
    let details = match usage_report {
        Ok(json) => {
            let usage = parse::usage(&json).map_err(|error| (error, 60))?;
            snapshot.windows = usage.windows;
            // 兩個報告都不含帳號 ID，單獨記錄積分的查詢時間，不將其視為同一時刻的讀數。
            use std::sync::atomic::Ordering;
            let now = chrono::Utc::now().timestamp();
            let credits = if CREDITS_RETRY_AT.load(Ordering::Relaxed) > now {
                None
            } else {
                match report(true) {
                    Ok(json) => parse::credits(&json),
                    Err(Failure::Consumed) => {
                        trip_guard(guard, exe);
                        return Err((TRIPPED.into(), 0));
                    }
                    Err(Failure::Login) => return Err(pause_at(pause, PauseReason::Login)),
                    Err(Failure::UnsupportedMode(_)) => {
                        return Err(("CLI 登入狀態已變化，請確認當前帳號後重新整理".into(), 0))
                    }
                    // /usage 剛成功，代表仍在登入狀態；/credits 逾時可能是指令被當成對話還在跑，30 分鐘內不再查積分。
                    Err(Failure::Temporary(error)) if error == cli::TIMEOUT => {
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
        Err(Failure::UnsupportedMode(mode)) => Details {
            mode: Some(mode),
            ..Default::default()
        },
        Err(Failure::Consumed) => {
            trip_guard(guard, exe);
            return Err((TRIPPED.into(), 0));
        }
        Err(Failure::Message(error)) => return Err((error, 0)),
        Err(Failure::Login) => return Err(pause_at(pause, PauseReason::Login)),
        // 逾時可能是登入流程卡住，也可能是 /usage 被當成對話還在跑，都停查。
        Err(Failure::Temporary(error)) if error == cli::TIMEOUT => {
            return Err(pause_at(pause, PauseReason::Timeout))
        }
        // 明確是斷網或限流才照原本的間隔重試；其餘分不清楚的一律停查。
        Err(Failure::Temporary(error)) if error == cli::NETWORK || error == cli::RATE_LIMITED => {
            return Err((error, 60))
        }
        Err(Failure::Temporary(_)) => return Err(pause_at(pause, PauseReason::Unknown)),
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

    fn temp_case(name: &str) -> (PathBuf, PathBuf, PathBuf, PathBuf) {
        let dir =
            std::env::temp_dir().join(format!("daozai-agy-pause-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let agy = dir.join("agy.exe");
        std::fs::write(&agy, b"v1").unwrap();
        (dir.join("guard.json"), dir.join("paused.json"), agy, dir)
    }

    #[test]
    fn pause_survives_restart_and_agy_update_until_manual_refresh() {
        let (guard, pause, agy, dir) = temp_case("restart");
        assert!(blocked(&guard, &pause, &agy).is_none());
        let (message, wait) = pause_at(&pause, PauseReason::Login);
        assert_eq!(wait, 0, "停查不設重試間隔，手動重新整理不會被退避擋住");
        assert!(message.contains("已暫停自動查詢") && message.contains("手動重新整理"));
        // 狀態只記在檔案裡：重開島仔後重新讀取，仍然停查。
        assert_eq!(blocked(&guard, &pause, &agy), Some(message.clone()));
        // agy 更新會解除誤耗額度保護，但不能解除停查，否則登入失效時又會自動查一次。
        let file = std::fs::File::options().write(true).open(&agy).unwrap();
        file.set_modified(std::time::SystemTime::now() + Duration::from_secs(5))
            .unwrap();
        drop(file);
        assert_eq!(blocked(&guard, &pause, &agy), Some(message));
        resume_at(&pause);
        assert!(
            blocked(&guard, &pause, &agy).is_none(),
            "手動重新整理後恢復"
        );
        std::fs::write(&pause, b"not json").unwrap();
        assert!(paused(&pause).is_some(), "內容讀不懂時仍當成停查");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(windows)]
    fn run_query(
        name: &str,
        usage: impl FnOnce() -> Result<serde_json::Value, Failure>,
    ) -> (
        Result<crate::quota::Snapshot, (String, u64)>,
        bool,
        Option<String>,
    ) {
        let (guard, pause, agy, dir) = temp_case(name);
        let mut usage = Some(usage);
        let mut credits_called = false;
        let result = query(
            &guard,
            &pause,
            &agy,
            || Ok(()),
            |credits| {
                if credits {
                    credits_called = true;
                    return Err(Failure::Temporary("unused".into()));
                }
                usage.take().unwrap()()
            },
        );
        let state = paused(&pause);
        std::fs::remove_dir_all(&dir).unwrap();
        (result, credits_called, state)
    }

    #[cfg(windows)]
    #[test]
    fn login_timeout_or_unreadable_failure_pauses_and_skips_credits() {
        for (name, failure, reason) in [
            ("login", Failure::Login, "未登入"),
            ("timeout", Failure::Temporary(cli::TIMEOUT.into()), "逾時"),
            (
                "unknown",
                Failure::Temporary("暫未讀到 Antigravity 用量，請稍後重試".into()),
                "無法判讀",
            ),
        ] {
            let (result, credits_called, state) = run_query(name, move || Err(failure));
            let (message, wait) = result.err().expect("應回報失敗");
            assert!(
                message.contains(reason) && message.contains("已暫停自動查詢"),
                "{message}"
            );
            assert_eq!(wait, 0);
            assert_eq!(
                state.as_deref(),
                Some(message.as_str()),
                "{name} 應寫入停查"
            );
            assert!(!credits_called, "{name}：/usage 失敗不應接著查 /credits");
        }
    }

    #[cfg(windows)]
    #[test]
    fn network_and_rate_limit_failures_keep_retrying_without_pause() {
        for (name, error) in [("network", cli::NETWORK), ("limited", cli::RATE_LIMITED)] {
            let (result, credits_called, state) =
                run_query(name, move || Err(Failure::Temporary(error.into())));
            assert_eq!(result.err(), Some((error.to_string(), 60)));
            assert!(state.is_none(), "{name} 能明確判斷，不停查");
            assert!(!credits_called);
        }
    }

    #[cfg(windows)]
    #[test]
    fn credits_login_failure_after_usage_succeeds_pauses() {
        let usage = serde_json::json!({
            "status": "SUCCESS",
            "num_turns": 0,
            "usage": { "total_tokens": 0 },
            "command": { "name": "usage", "data": { "groups": [] } }
        });
        let (guard, pause, agy, dir) = temp_case("credits");
        let result = query(
            &guard,
            &pause,
            &agy,
            || Ok(()),
            |credits| {
                if credits {
                    Err(Failure::Login)
                } else {
                    Ok(usage.clone())
                }
            },
        );
        assert!(result
            .err()
            .is_some_and(|(message, _)| message.contains("已暫停自動查詢")));
        assert!(paused(&pause).is_some());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
