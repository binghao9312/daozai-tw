//! 透過已連線的官方 CLI 取得用量，複用島仔的 AI Usage 面板。
//! 斜線指令由 CLI 本機處理，不送出對話、不消耗額度；萬一被當成對話送出，會停止查詢直到 agy 更新或使用者重新連線。
use std::path::{Path, PathBuf};

#[cfg(windows)]
mod cli;
#[cfg(any(windows, test))]
mod parse;

pub(crate) const INSTALL_URL: &str = "https://antigravity.google/docs/getting-started?tab=cli";
pub(crate) const CLI_MISSING: &str = "請先安裝 Antigravity CLI";
pub(crate) const CLI_OLD: &str = "請更新 Antigravity CLI 後再連線";
pub(crate) const CLI_UNTRUSTED: &str = "無法驗證 Antigravity CLI 的 Google 簽章，請從官網重新安裝";
pub(crate) const LOGIN_REQUIRED: &str = "請在 Antigravity CLI 中登入";
pub(crate) const SLASH_DISABLED: &str = "請在 Antigravity CLI 啟用斜線指令後重新整理";
#[cfg(any(windows, test))]
const TRIPPED: &str = "agy 把斜線指令當成一般對話處理，已停止查詢以免消耗額度；請更新 agy 後重新連線";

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
    Some(format!("{}:{}", modified.as_secs(), modified.subsec_nanos()))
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
        serde_json::json!({"agy": agy.to_str(), "stamp": stamp(agy)}).to_string().as_bytes(),
    );
}

fn clear_guard_at(guard: &Path) {
    let _ = std::fs::remove_file(guard);
}

/// 使用者重新連線時解除先前的誤耗額度保護。
pub(super) fn clear_guard() {
    clear_guard_at(&guard_path());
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
        let guard = guard_path();
        if let Some(message) = guarded(&guard, &exe) {
            return Err((message, 0));
        }
        let _verified_file = lock_official_cli(&exe).ok_or((CLI_UNTRUSTED.into(), 0))?;
        let mut snapshot = super::Snapshot {
            plan: "當前 CLI 帳號".into(),
            ..Default::default()
        };
        // 版本與斜線指令設定每次輪詢只核對一次，/usage 和 /credits 共用。
        let usage_report = cli::preflight(&exe).and_then(|()| cli::report(&exe, false));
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
                    match cli::report(&exe, true) {
                        Ok(json) => parse::credits(&json),
                        Err(Failure::Consumed) => {
                            trip_guard(&guard, &exe);
                            return Err((TRIPPED.into(), 0));
                        }
                        Err(Failure::Login | Failure::UnsupportedMode(_)) => {
                            return Err(("CLI 登入狀態已變化，請確認當前帳號後重新整理".into(), 0))
                        }
                        // 與 /usage 相同：逾時可能是指令被當成對話還在跑，30 分鐘內不再查積分。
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
                trip_guard(&guard, &exe);
                return Err((TRIPPED.into(), 0));
            }
            Err(Failure::Login) => return Err((LOGIN_REQUIRED.into(), 120)),
            Err(Failure::Message(error)) => return Err((error, 0)),
            // 逾時也可能是 /usage 被當成對話送出還在跑，拉長重試間隔，避免每分鐘都可能消耗額度。
            Err(Failure::Temporary(error)) => {
                let wait = if error == cli::TIMEOUT { TIMEOUT_RETRY } else { 60 };
                return Err((error, wait));
            }
        };
        snapshot.antigravity = Some(details);
        Ok(snapshot)
    }
    #[cfg(not(windows))]
    {
        let _ = source;
        Err((CLI_MISSING.into(), 0))
    }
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
        super::AntigravityDisplay::Gemini => vec![groups
            .iter()
            .position(|g| g.name == "Gemini")
            .unwrap_or(0)],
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
}
