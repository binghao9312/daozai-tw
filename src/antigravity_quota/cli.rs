use std::{
    env,
    fs::File,
    io::{self, Read},
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};

use serde_json::Value;
use windows::{
    core::PCWSTR,
    Win32::{
        Foundation::{HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT},
        System::{
            JobObjects::{
                AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
                SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
                JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            },
            Threading::{
                GetExitCodeProcess, TerminateProcess, WaitForSingleObject, CREATE_NO_WINDOW,
            },
        },
    },
};

use super::{
    Failure, Mode, CLI_MISSING, CLI_OLD, NETWORK, RATE_LIMITED, SLASH_DISABLED, TIMEOUT,
};

const MAX_REPORT: u64 = 1024 * 1024;
const MAX_DIAGNOSTICS: u64 = 64 * 1024;
const UPDATE_KEY: &str = "AGY_CLI_DISABLE_AUTO_UPDATE";
const START_ERROR: &str = "無法在背景啟動 Antigravity CLI，請檢查安裝或系統原則";
const SETTINGS_ERROR: &str = "無法核對 Antigravity CLI 的斜線指令設定，請檢查 CLI 設定";

pub(super) fn discover() -> Option<PathBuf> {
    let local = env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let standard = local.iter().flat_map(|root| {
        [
            root.join("agy/bin/agy.exe"),
            root.join("Microsoft/WinGet/Links/agy.exe"),
        ]
    });
    let path = env::var_os("PATH").unwrap_or_default();
    standard
        .chain(env::split_paths(&path).map(|dir| dir.join("agy.exe")))
        .find(|exe| exe.is_absolute() && exe.is_file())
}

/// 查詢前的核對：執行檔、CLI 版本與斜線指令設定。每次輪詢只跑一次，再分別查 `/usage` 與 `/credits`。
pub(super) fn preflight(exe: &Path) -> Result<(), Failure> {
    if !exe.is_absolute()
        || !exe
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("agy.exe"))
        || !exe.is_file()
    {
        return Err(Failure::Message(CLI_MISSING.into()));
    }
    let version = run(exe, "--version", &env::temp_dir(), Duration::from_secs(5))?;
    if version.code != 0 || !supports_read_only_report(&version.stdout) {
        return Err(Failure::Message(CLI_OLD.into()));
    }
    check_settings()
}

/// 執行一次唯讀報告。呼叫前要先通過 [`preflight`]。
pub(super) fn report(exe: &Path, credits: bool) -> Result<Value, Failure> {
    let work_dir = env::temp_dir();
    let command = if credits { "credits" } else { "usage" };
    let arguments = if credits {
        "--disable-slash-commands=false -p /credits --output-format json"
    } else {
        "--disable-slash-commands=false -p /usage --output-format json"
    };
    let result = run(exe, arguments, &work_dir, Duration::from_secs(20))?;
    let json = serde_json::from_slice::<Value>(without_bom(&result.stdout)).unwrap_or(Value::Null);
    if consumed(&json, command) {
        return Err(Failure::Consumed);
    }
    if result.code == 0
        && json["status"].as_str() == Some("SUCCESS")
        && json["num_turns"].as_u64() == Some(0)
        && json["command"]["name"].as_str() == Some(command)
        && json["command"]["data"].is_object()
    {
        return Ok(json);
    }
    Err(classify_failure(&result, &json))
}

/// 回應是否顯示斜線指令被當成一般對話送出（會消耗額度）：有回合、有 token、建立了對話，或成功但不是預期指令。
fn consumed(v: &Value, expected_command: &str) -> bool {
    v["num_turns"].as_i64().is_some_and(|n| n > 0)
        || v["usage"]["total_tokens"].as_i64().is_some_and(|n| n > 0)
        || v["conversation_id"]
            .as_str()
            .is_some_and(|id| !id.trim().is_empty())
        || (v["status"].as_str() == Some("SUCCESS")
            && v["command"]["name"].as_str() != Some(expected_command))
}

fn without_bom(bytes: &[u8]) -> &[u8] {
    bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes)
}

fn supports_read_only_report(stdout: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(without_bom(stdout)) else {
        return false;
    };
    let line = text.trim().lines().next().unwrap_or_default();
    let version = [
        "Antigravity CLI version ",
        "Antigravity CLI ",
        "agy version ",
        "agy ",
    ]
    .iter()
    .find_map(|prefix| line.strip_prefix(prefix))
    .unwrap_or(line)
    .trim();
    let version = version.strip_prefix('v').unwrap_or(version);
    let version = version
        .split_once('+')
        .map_or(version, |(version, _)| version);
    let numbers = version
        .split('.')
        .map(str::parse::<u32>)
        .collect::<Result<Vec<_>, _>>();
    matches!(numbers.as_deref(), Ok([major, minor, patch]) if (*major, *minor, *patch) >= (1, 1, 11))
}

fn check_settings() -> Result<(), Failure> {
    let home = env::var_os("USERPROFILE")
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .or_else(env::home_dir)
        .ok_or_else(|| Failure::Message(SETTINGS_ERROR.into()))?;
    check_settings_file(&home.join(".gemini/antigravity-cli/settings.json"))?;
    if let Some(root) = env::var_os("ANTIGRAVITY_HOME").filter(|value| !value.is_empty()) {
        let root = PathBuf::from(root);
        if !root.is_absolute() {
            return Err(Failure::Message(SETTINGS_ERROR.into()));
        }
        check_settings_file(&root.join("settings.json"))?;
        check_settings_file(&root.join("antigravity-cli/settings.json"))?;
    }
    Ok(())
}

fn check_settings_file(path: &Path) -> Result<(), Failure> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(_) => return Err(Failure::Message(SETTINGS_ERROR.into())),
    };
    let bad_settings = || Failure::Message(SETTINGS_ERROR.into());
    let bytes = read_bounded(file, MAX_REPORT).map_err(|_| bad_settings())?;
    let value = serde_json::from_slice::<Value>(without_bom(&bytes)).map_err(|_| bad_settings())?;
    let settings = value.as_object().ok_or_else(bad_settings)?;
    match settings.get("disableSlashCommands") {
        Some(Value::Bool(true)) => Err(Failure::Message(SLASH_DISABLED.into())),
        Some(Value::Bool(false)) | None => Ok(()),
        _ => Err(bad_settings()),
    }
}

fn classify_failure(output: &Output, json: &Value) -> Failure {
    // 来自 CLI 的诊断只用于本地分类，界面和日志使用固定提示。
    let text_error = if output.code != 0 && json.is_null() {
        String::from_utf8_lossy(&output.stdout)
    } else {
        "".into()
    };
    let diagnostic = format!(
        "{}\n{}\n{}\n{}",
        String::from_utf8_lossy(&output.stderr),
        json["error"].as_str().unwrap_or_default(),
        json["response"].as_str().unwrap_or_default(),
        text_error,
    )
    .to_ascii_lowercase();
    let has = |words: &[&str]| words.iter().any(|word| diagnostic.contains(word));
    if has(&["ai studio"]) && has(&["api key", "gemini_api_key"]) {
        Failure::UnsupportedMode(Mode::ApiKey)
    } else if has(&["workspace", "organization", "administrator"])
        && has(&[
            "has disabled access",
            "access is disabled",
            "turned off access",
        ])
    {
        Failure::UnsupportedMode(Mode::WorkspaceDenied)
    } else if has(&["pay-as-you-go", "pay as you go"])
        && has(&["no quota", "not available", "not supported"])
    {
        Failure::UnsupportedMode(Mode::Cloud)
    } else if has(&["enterprise", "business account"])
        && has(&["no quota", "not available", "not supported"])
    {
        Failure::UnsupportedMode(Mode::Enterprise)
    } else if has(&["workspace account"]) && has(&["no quota", "not available", "not supported"]) {
        Failure::UnsupportedMode(Mode::Workspace)
    } else if has(&[
        "authentication required",
        "not logged in",
        "not signed in",
        "login required",
        "unauthenticated",
        "please sign in",
        "please authenticate",
    ]) {
        Failure::Login
    } else if has(&["too many requests", "resource_exhausted", "status code 429"]) {
        Failure::Temporary(RATE_LIMITED.into())
    } else if has(&[
        "no such host",
        "network is unreachable",
        "getaddrinfo",
        "connectex",
        "dial tcp",
    ]) {
        // 只認明確的連線失敗訊息，分不清楚的會落到下面的「暫未讀到」，由呼叫端計次停查。
        Failure::Temporary(NETWORK.into())
    } else {
        Failure::Temporary("暫未讀到 Antigravity 用量，請稍後重試".into())
    }
}

struct Output {
    code: u32,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}

thread_local! {
    static LAST_EXIT: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) };
}

/// 本執行緒最近一次 CLI 程序的結束碼，供診斷紀錄使用；沒跑完（逾時或啟動失敗）時是 `None`。
pub(super) fn last_exit_code() -> Option<u32> {
    LAST_EXIT.get()
}

fn handle(value: &OwnedHandle) -> HANDLE {
    HANDLE(value.as_raw_handle())
}

/// 以隱藏主控台（`CREATE_NO_WINDOW`）啟動官方 CLI，並在啟動後立刻放進「關閉即結束」的 Job，逾時或結束時整棵程序樹一起回收。
///
/// - 為何不用 `DETACHED_PROCESS`：上游 cf4d502 曾改用分離程序，讓 CLI 沒有主控台、打不開 CONIN$，以免背景查詢
///   彈出 Google 登入。但 agy 1.6.1 每次查詢都會啟動外掛（MCP、hook 的 node、python、npx），沒有主控台可繼承時，
///   每個外掛各自建立一個可見的主控台視窗，每 3 分鐘跳出一批。改用隱藏主控台後，外掛繼承同一個看不見的主控台。
/// - 已知風險：CLI 能開啟隱藏主控台的 CONIN$，登入失效時可能在背景開啟一次 Google 登入頁。agy 1.6.1 上無法在不登出
///   使用者的情況下驗證（以空的使用者目錄執行仍為登入狀態）。因此確認未登入就停止自動查詢，直到使用者手動
///   重新整理；逾時或無法判讀連續兩次才停查（見 `super::Files::usage_failed`），登入卡住時最多開兩次。
/// - 上游版本用 `CreateProcessW` 搭配 `PROC_THREAD_ATTRIBUTE_HANDLE_LIST` 和自組環境區塊，在部分電腦上
///   `agy -p /usage` 會一直不結束、每次都逾時；這裡用標準庫建立程序，實測約 2.5 秒完成。
fn start(
    exe: &Path,
    arguments: &str,
    dir: &Path,
) -> io::Result<(OwnedHandle, OwnedHandle, File, File)> {
    use std::os::windows::{io::IntoRawHandle, process::CommandExt};
    let job = unsafe { OwnedHandle::from_raw_handle(CreateJobObjectW(None, PCWSTR::null())?.0) };
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    unsafe {
        SetInformationJobObject(
            handle(&job),
            JobObjectExtendedLimitInformation,
            (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )?;
    }
    let mut child = Command::new(exe)
        .args(arguments.split_whitespace())
        .current_dir(dir)
        // 每次查詢沿用目前環境，只關閉本次官方 CLI 程序的自動更新。
        .env(UPDATE_KEY, "true")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        // 隱藏主控台：外掛子程序繼承它，不會各自跳出主控台視窗。
        .creation_flags(CREATE_NO_WINDOW.0)
        .spawn()?;
    // 不提供輸入：關閉寫入端，CLI 讀到 EOF。
    drop(child.stdin.take());
    let stdout = child.stdout.take().ok_or(io::ErrorKind::BrokenPipe)?;
    let stderr = child.stderr.take().ok_or(io::ErrorKind::BrokenPipe)?;
    let process = unsafe { OwnedHandle::from_raw_handle(child.into_raw_handle()) };
    if unsafe { AssignProcessToJobObject(handle(&job), handle(&process)) }.is_err() {
        unsafe {
            let _ = TerminateProcess(handle(&process), 1);
        }
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok((
        job,
        process,
        File::from(OwnedHandle::from(stdout)),
        File::from(OwnedHandle::from(stderr)),
    ))
}

fn read_bounded(read: impl Read, maximum: u64) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    read.take(maximum + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > maximum {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(bytes)
}

fn read_pipe(pipe: File, limit: u64) -> io::Result<Receiver<io::Result<Vec<u8>>>> {
    let (send, receive) = mpsc::sync_channel(1);
    std::thread::Builder::new().spawn(move || {
        let _ = send.send(read_bounded(pipe, limit));
    })?;
    Ok(receive)
}

fn run(exe: &Path, arguments: &str, dir: &Path, timeout: Duration) -> Result<Output, Failure> {
    LAST_EXIT.set(None);
    let deadline = Instant::now() + timeout;
    let start_error = |_| Failure::Message(START_ERROR.into());
    let (job, process, stdout, stderr) = start(exe, arguments, dir).map_err(start_error)?;
    let pipe_error = |_| Failure::Temporary("無法讀取 Antigravity CLI 輸出".into());
    let stdout = read_pipe(stdout, MAX_REPORT).map_err(pipe_error)?;
    let stderr = read_pipe(stderr, MAX_DIAGNOSTICS).map_err(pipe_error)?;
    let wait = deadline
        .saturating_duration_since(Instant::now())
        .as_millis() as u32;
    match unsafe { WaitForSingleObject(handle(&process), wait) } {
        WAIT_OBJECT_0 => {}
        WAIT_TIMEOUT => return Err(Failure::Temporary(TIMEOUT.into())),
        _ => return Err(Failure::Temporary("無法讀取 Antigravity CLI 狀態".into())),
    }
    let mut code = 0;
    unsafe { GetExitCodeProcess(handle(&process), &mut code) }
        .map_err(|_| Failure::Temporary("無法讀取 Antigravity CLI 狀態".into()))?;
    LAST_EXIT.set(Some(code));
    drop(job);
    let receive = |pipe: Receiver<io::Result<Vec<u8>>>| {
        let wait = deadline.saturating_duration_since(Instant::now());
        pipe.recv_timeout(wait)
            .map_err(|_| Failure::Temporary(TIMEOUT.into()))?
            .map_err(pipe_error)
    };
    Ok(Output {
        code,
        stdout: receive(stdout)?,
        stderr: receive(stderr)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quota_process_has_hidden_console_shared_with_its_children() {
        let exe = env::current_exe().unwrap();
        let module = module_path!().split_once("::").unwrap().1;
        let args = format!("--exact {module}::quota_hidden_console_fixture --ignored");
        let output = run(&exe, &args, exe.parent().unwrap(), Duration::from_secs(10))
            .ok()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert_eq!(output.code, 0, "{stdout}");
        assert!(stdout.contains("1 passed"), "{stdout}");
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetConsoleWindow() -> isize;
        fn GetConsoleProcessList(list: *mut u32, count: u32) -> u32;
    }

    #[link(name = "user32")]
    extern "system" {
        fn IsWindowVisible(window: isize) -> i32;
    }

    /// 主控台視窗不存在或不可見。
    fn console_window_hidden() -> bool {
        let window = unsafe { GetConsoleWindow() };
        window == 0 || unsafe { IsWindowVisible(window) } == 0
    }

    /// 由額度子程序啟動：有主控台（可開啟 CONIN$）但視窗不可見，且模擬外掛的子程序沿用同一個主控台。
    #[test]
    #[ignore = "供額度子程序測試啟動"]
    fn quota_hidden_console_fixture() {
        use windows::{
            core::w,
            Win32::{
                Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE},
                Storage::FileSystem::{
                    CreateFileW, GetFileType, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ,
                    FILE_SHARE_WRITE, FILE_TYPE_PIPE, OPEN_EXISTING,
                },
            },
        };

        let stdin = HANDLE(io::stdin().as_raw_handle());
        assert_eq!(unsafe { GetFileType(stdin) }, FILE_TYPE_PIPE);
        let console_input = unsafe {
            CreateFileW(
                w!("CONIN$"),
                (GENERIC_READ | GENERIC_WRITE).0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_FLAGS_AND_ATTRIBUTES(0),
                None,
            )
        }
        .expect("額度子程序應有隱藏主控台，外掛才能繼承");
        unsafe { CloseHandle(console_input).unwrap() };
        assert!(console_window_hidden(), "主控台視窗不可見");

        // 和外掛一樣，不帶任何旗標啟動子程序，應沿用同一個主控台，不另開視窗。
        let module = module_path!().split_once("::").unwrap().1;
        let status = std::process::Command::new(env::current_exe().unwrap())
            .args([
                "--exact",
                &format!("{module}::quota_console_child_fixture"),
                "--ignored",
            ])
            .env("DAOZAI_CONSOLE_PARENT", std::process::id().to_string())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .unwrap();
        assert!(status.success(), "外掛子程序應繼承同一個隱藏主控台");
    }

    #[test]
    #[ignore = "供額度子程序測試啟動"]
    fn quota_console_child_fixture() {
        let parent: u32 = env::var("DAOZAI_CONSOLE_PARENT").unwrap().parse().unwrap();
        let mut list = [0u32; 64];
        let count = unsafe { GetConsoleProcessList(list.as_mut_ptr(), list.len() as u32) };
        assert!(count > 0, "子程序應有主控台");
        assert!(
            list[..(count as usize).min(list.len())].contains(&parent),
            "子程序應和額度子程序共用主控台"
        );
        assert!(console_window_hidden(), "子程序的主控台視窗不可見");
    }

    #[test]
    fn version_must_support_read_only_slash_commands() {
        assert!(!supports_read_only_report(b"1.1.10"));
        assert!(!supports_read_only_report(
            b"Antigravity CLI v1.1.11-preview.2"
        ));
        assert!(!supports_read_only_report(b"unverified client 1.5.13"));
        assert!(supports_read_only_report(b"agy version 1.1.11\r\n"));
        assert!(supports_read_only_report(b"Antigravity CLI v1.5.13"));
        assert!(supports_read_only_report(b"1.10.0"));
    }

    #[test]
    fn unsupported_login_type_requires_a_matching_diagnostic() {
        let mut output = Output {
            code: 2,
            stdout: Vec::new(),
            stderr: Vec::new(),
        };
        assert!(matches!(
            classify_failure(&output, &Value::Null),
            Failure::Temporary(_)
        ));
        output.stderr = b"No account quota when using a Gemini API key. Check AI Studio.".to_vec();
        assert!(matches!(
            classify_failure(&output, &Value::Null),
            Failure::UnsupportedMode(Mode::ApiKey)
        ));
        output.stderr = b"authentication required".to_vec();
        assert!(matches!(
            classify_failure(&output, &Value::Null),
            Failure::Login
        ));
    }

    #[test]
    fn process_runner_collects_output_and_enforces_timeout() {
        let exe = env::current_exe().unwrap();
        let dir = exe.parent().unwrap();
        let output = run(&exe, "--list", dir, Duration::from_secs(5))
            .ok()
            .unwrap();
        assert_eq!(output.code, 0);
        let stdout = String::from_utf8(output.stdout).unwrap();
        assert!(stdout.contains("process_runner_collects_output_and_enforces_timeout"));
        assert!(read_bounded(&b"123"[..], 2).is_err());

        let module = module_path!().split_once("::").unwrap().1;
        let args = format!("--exact {module}::process_runner_timeout_fixture --ignored");
        assert!(matches!(
            run(&exe, &args, dir, Duration::from_millis(250)),
            Err(Failure::Temporary(message)) if message == TIMEOUT
        ));
    }

    #[test]
    #[ignore = "需要透過 DAOZAI_TEST_OFFICIAL_AGY 指定官方簽名的 CLI，僅執行版本查詢"]
    fn official_google_cli_passes_the_native_version_probe() {
        let exe = PathBuf::from(env::var_os("DAOZAI_TEST_OFFICIAL_AGY").unwrap())
            .canonicalize()
            .unwrap();
        let _verified = super::super::lock_official_cli(&exe).expect("官方 CLI 應透過簽名校驗");
        let output = run(
            &exe,
            "--disable-slash-commands=false --version",
            &env::temp_dir(),
            Duration::from_secs(10),
        )
        .ok()
        .expect("官方 CLI 應返回版本報告");
        assert_eq!(output.code, 0);
        assert!(supports_read_only_report(&output.stdout));
    }

    #[test]
    #[ignore = "需要透過 DAOZAI_TEST_OFFICIAL_AGY 指定官方 CLI；實際查一次 /usage 與 /credits，只印出結構摘要"]
    fn official_cli_reports_usage_and_credits() {
        let exe = PathBuf::from(env::var_os("DAOZAI_TEST_OFFICIAL_AGY").unwrap())
            .canonicalize()
            .unwrap();
        preflight(&exe).ok().expect("官方 CLI 應通過版本與設定核對");
        let usage = report(&exe, false).ok().expect("應取得 /usage 報告");
        let groups = usage["command"]["data"]["groups"]
            .as_array()
            .map_or(0, Vec::len);
        let credits = report(&exe, true).ok().expect("應取得 /credits 報告");
        let has_credits = credits["command"]["data"]["remaining_credits"].is_number();
        println!("usage groups={groups}, credits present={has_credits}");
        assert!(groups > 0 && has_credits);
    }

    #[test]
    fn consumed_guard_detects_chat_turns_and_accepts_usage_report() {
        use serde_json::json;
        assert!(!consumed(
            &json!({"status": "SUCCESS", "num_turns": 0, "conversation_id": "", "usage": {"total_tokens": 0}, "command": {"name": "usage", "data": {}}}),
            "usage"
        ));
        for chat in [
            json!({"status": "SUCCESS", "num_turns": 1, "conversation_id": "", "response": "hi"}),
            json!({"status": "SUCCESS", "num_turns": 0, "conversation_id": "", "usage": {"total_tokens": 42}, "command": {"name": "usage", "data": {"groups": []}}}),
            json!({"status": "SUCCESS", "num_turns": 0, "conversation_id": "abc", "response": "hi"}),
            json!({"status": "SUCCESS", "response": "usage path does not exist"}),
        ] {
            assert!(consumed(&chat, "usage"), "應觸發誤耗額度保護：{chat}");
        }
        assert!(!consumed(&Value::Null, "usage"));
    }

    #[test]
    #[ignore = "供用量子程序測試啟動"]
    fn process_runner_timeout_fixture() {
        std::thread::sleep(Duration::from_secs(3));
    }
}
