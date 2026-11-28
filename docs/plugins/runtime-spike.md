# 島仔外掛執行環境實測

**評審建議：首發優先考慮 QuickJS。** 島仔已經隨應用釋出 QuickJS，作者可以用文字編輯器改指令碼；WASM 的優勢是 Rust 業務邏輯可以繼續用 Rust 編寫，指令額度也更容易重複測試。本次只驗證同一款倒計時。一次載入十個例項的熱中位數為 WASM 4.12 ms、QuickJS 12.28 ms；兩者的體積增量分別為 1.163 MiB 和 0.152 MiB。如果首發作者主要是已有 Rust 模組的維護者，值得拿他們實際要遷移的模組再比較一次。最終選型由小唐決定。

## 同一款外掛，兩套實現

使用者在「待辦與置物」設定標題和目標日期，展開島後看到“距離紀念日還有 N 天”。宿主提供按本地日曆計算的目標日和今天的日期序號，外掛算差值，先讀上次顯示值再存本次結果。宿主繪製卡片、校驗配置並原子寫盤。兩個引擎各用自己的資料目錄。對照樣本使用同一套繪製、設定控制元件、重新整理節奏和儲存橋接。

| 真實視窗截圖 | QuickJS | WASM |
| --- | --- | --- |
| 同一程式的獨立驗證視窗 | ![QuickJS 實際執行的倒計時和設定](evidence/js.png) | ![WASM 實際執行的倒計時和設定](evidence/wasm.png) |

截圖由 eframe 渲染並讀回幀緩衝。驗證視窗呼叫與島內實驗入口相同的 `View::draw`、`View::settings`，獨立執行便於複測。正常島體的入口是 `--sdk-live`，在本次驗證中臨時使用待辦頁和對應設定頁；正式模組註冊、集市和通用設定渲染屬於後續 SDK 工作。

## 同機對比

| 維度 | QuickJS · rquickjs 0.8.1 | WASM · wasmi 0.46.0 |
| --- | --- | --- |
| release 程式（預設 22,366,208 B） | 22,525,440 B；增加 **0.152 MiB** | 23,585,792 B；增加 **1.163 MiB** |
| 載入 1 個（首輪 / 熱中位 / 熱 P95） | 20.95 / **1.24** / 1.69 ms | 14.43 / **0.41** / 0.88 ms |
| 載入 10 個（首輪 / 熱中位 / 熱 P95） | 50.28 / **12.28** / 13.86 ms | 31.89 / **4.12** / 5.84 ms |
| 11 月 17 日舊驗證視窗的程序 CPU（複測見下文） | 4015.62 ms / 30.02 s（單核 13.378%） | 937.50 ms / 30.01 s（單核 3.124%） |
| 同一取樣視窗的程序 CPU 週期數 | 9,930,499,926 週期 | 2,406,870,340 週期 |
| 程序工作集（中位 / 峰值） | 79.66 / 83.92 MiB | 80.24 / 80.87 MiB |
| 只重新整理資料，無視窗（單核 CPU / 工作集中位） | 0.00 ms / 30.01 s；10.99 MiB | 0.00 ms / 30.01 s；11.07 MiB |
| 死迴圈 / 異常 / 超記憶體後 | 3/3 中止；同一例項均能再次重新整理，死迴圈在 30.635 ms 返回 | 3/3 中止；同一例項均能再次重新整理，死迴圈在 0.125 ms 返回 |
| 許可權 | 未宣告請求 -1、已宣告 204；檔案模組和直連網路入口不可用 | 未宣告請求 -1、已宣告 204；未註冊的 WASI 檔案匯入連結失敗 |
| 作者程式碼行數（倒計時 / 含故障用例） | 6 / 14 行；直接執行指令碼 | 19 / 38 行；Rust 編譯為 335 位元組 WASM |
| 儲存一行到出現新畫面（單次） | 519 ms，含準備 0.9 ms | 2551 ms，含準備 2068.9 ms |
| 從本體抽取數字範圍（原控制元件 1 行） | 新指令碼 5 行程式碼；3/3 輸入符合原範圍 | 新 Rust 原始碼 16 行；3/3 輸入符合原範圍 |
| 依賴和 CI 實際執行 | 沿用既有引擎；本次跑過指令碼、Windows 宿主編譯、截圖 | 鎖檔案新增可選直譯器依賴樹；本次額外安裝 WASM 編譯目標，編譯、連結並執行兩個外掛樣本 |

測量日期為 2026 年 11 月 17 日。基線提交 `efb8266`，Windows x64、Intel Core i5-12450H、12 個邏輯處理器、16 GB 記憶體。三份 exe 均用 Rust 1.96.1、同一份鎖檔案、同一 release 配置（LTO、單程式碼生成單元、剝離符號）。增量包含共用的驗證視窗、命令列和測量程式碼。1 MiB = 1,048,576 位元組。完整資料見[測量結果](evidence/results.json)、[QuickJS 載入原始樣本](evidence/js-load.json)、[WASM 載入原始樣本](evidence/wasm-load.json)。

載入計時包括讀外掛與配置、例項化、第一次回撥和儲存；10 個外掛在同一程序內保持 10 份例項，同時存活。每組先跑一次，再重複 20 次取中位數與第 95 百分位。第一輪包含檔案系統快取狀態的影響；時間從宿主開始裝外掛算起。執行開銷按可見驗證視窗每秒重新整理一張卡測量，預熱 3 秒後每秒取一次工作集，共 30 次。CPU 百分比按一個邏輯核折算，包含宿主、視窗事件、繪製和引擎，不能據一次低負載取樣判斷引擎快慢。作為對照，無視窗模式每秒呼叫同一條重新整理路徑，共完成 35 次，取中間 30 秒的 CPU 和工作集；Windows 程序 CPU 計時可能捨入到 0。修改時延從儲存一行“天數 +1”算起，含必要的編譯、重新啟動驗證視窗、讀回並儲存畫面；另用獨立程序核對天數確實增加。這裡沒有實現開發者模式的自動熱過載。

## 11 月 19 日複測：視窗為什麼會出現四倍差距

**原表比較的是兩個視窗程序在各自 30 秒內的總 CPU。用這個數字估算外掛執行成本，會把桌面觸發的重繪也算給引擎。** 舊預覽只在開啟時建立一次引擎；之後每次繪製先判斷是否到了重新整理時間，真正到期才呼叫外掛。正常島體的本地開發包則在每次重新整理時新建環境並在背景執行。兩條路徑見[預覽](../../spike/ui.rs)和[本地外掛](../../spike/local.rs)。

先重跑原來的兩個 release 檔案，沿用預熱 3 秒、取 30 秒的口徑，按 QuickJS、WASM、WASM、QuickJS 順序執行，單核 CPU 依次為 0.260%、0.156%、0.104%、0.208%。隨後將兩種引擎編入**同一個程式**，給視窗加上繪製次數、實際呼叫次數以及重新整理函式總耗時三個計數。每個新視窗首次報告計數後再預熱 5 秒，採 20 次，每次間隔約 1 秒。

| 視窗條件 | 引擎 | 實測繪製幀數 | 實際呼叫次數 | 全部重新整理累計耗時 | 程序單核 CPU |
| --- | --- | ---: | ---: | ---: | ---: |
| 原垂直同步，第 1 輪 | QuickJS | 136 | 12 | 0.234 ms | 9.592% |
| 原垂直同步，第 1 輪 | WASM | 22 | 11 | 0.175 ms | 0.149% |
| 原垂直同步，交換順序 | WASM | 22 | 11 | 0.173 ms | 0.000%¹ |
| 原垂直同步，交換順序 | QuickJS | 22 | 11 | 0.254 ms | 0.682% |
| 與正常島體一致，關閉垂直同步 | QuickJS | 22 | 11 | 0.261 ms | 0.376% |
| 同上 | WASM | 22 | 11 | 0.206 ms | 0.301% |
| 關閉垂直同步，每 16 ms 請求重繪 | QuickJS | 29,943 | 21 | 0.423 ms | 129.457% |
| 同上 | WASM | 30,841 | 22 | 0.373 ms | 129.546% |

¹ Windows 程序時間按時間片計量，短區間可能讀到零。表中按一個邏輯核折算；多個執行緒合計可以超過 100%。幀數與呼叫數來自視窗約每秒釋出的計數，起止點與程序取樣可能相差一個釋出間隔。

同一個 QuickJS 程式在原視窗設定下，兩輪用掉的程序 CPU 時間分別為 1921.875 ms 和 140.625 ms，指令碼重新整理總耗時卻相差不到 0.03 ms。第一輪實際多畫 114 幀，視窗有 6 個取樣點處於背景。再只加快重繪，兩種引擎都升到約 129.5%，指令碼仍約每秒呼叫一次。這裡 16 ms 是請求值，egui 會先扣掉預計的繪製時間，短請求可觸發立即重畫。故意加密重繪的兩行僅用於驗證原因。[egui 的重繪排程](../../vendor/egui/src/context.rs)

複測定位到了**視窗渲染負載和取樣條件**，排除了“QuickJS 每幀重新解析或執行倒計時”對這個差距的解釋。驗證視窗已與 Windows 正常島體採用相同的垂直同步設定。11 月 17 日沒有記錄當時的幀數、焦點和驅動等待，無法回推當日究竟是哪次視窗事件造成 13.378%，也沒有證據把整個差額都歸給垂直同步。

### 正常島體裝十個外掛

這裡啟動的是正常島體，使用同一份帶兩種引擎的 release 程式和獨立的資料目錄。為保留日常使用的島仔，測量例項跳過單例項檢查、托盤圖示和安裝體積登記。每個已啟用的包有自己的 ID、設定和儲存記錄，使用發薪倒計時的真實指令碼，另在儲存裡記下成功重新整理次數。原生視窗、模組檢查、背景執行外掛、繪製和系統取樣均使用正常入口。

| 開啟的倒計時 | 取樣時長 | 單核 CPU | 工作集中位 / 峰值 | 各外掛成功呼叫次數（開始 → 結束） |
| --- | ---: | ---: | ---: | --- |
| 0 個 | 72.44 s | 11.540% | 129.71 / 133.75 MiB | 無外掛 |
| 10 個 | 70.12 s | 11.276% | 131.23 / 133.89 MiB | 每個均為 1 → 2 |
| 10 個 | 71.55 s | 11.858% | 131.13 / 135.04 MiB | 每個均為 1 → 2 |
| 0 個 | 70.91 s | 11.215% | 129.96 / 132.52 MiB | 無外掛 |

十個倒計時的兩輪工作集中位為 **131.13–131.23 MiB**，比兩輪空島的中位約多 1.2–1.5 MiB。十外掛程序的單核 CPU 為 **11.276%–11.858%**。四輪都在可見的 Windows 桌面測量；最後三輪都在 70 個取樣點檢測到滑鼠位於島體視窗範圍內。程序值包含島體繪製及其他背景工作，兩個小範圍樣本不足以給出每個外掛的固定 CPU 成本。本次負載是每分鐘更新一次的文字卡片，實時歌詞或外部裝置查詢需要各自實測。[逐輪資料、桌面狀態和程式雜湊](evidence/cpu-review.json) · [複測指令碼](../../spike/measure_cpu.py)

## 故障、許可權與重啟

| 注入的情況 | QuickJS 實際返回 | WASM 實際返回 |
| --- | --- | --- |
| 死迴圈 | `Err(Exception)`；30.635 ms | `Err(Error { kind: TrapCode(OutOfFuel) })`；0.125 ms |
| 異常 | `Err(Exception)`；0.215 ms | `Err(Error { kind: TrapCode(UnreachableCodeReached) })`；0.003 ms |
| 記憶體上限 | `Err(Exception)`；0.246 ms | `Err(Error { kind: TrapCode(GrowthOperationLimited) })`；0.009 ms |
| 未宣告聯網 | `Ok(-1)`；0.816 ms | `Ok(-1)`；0.054 ms |
| 已宣告模擬傳輸 | `Ok(204)`；0.007 ms | `Ok(204)`；0.019 ms |
| 直接檔案訪問 | `Exception generated by QuickJS` | `cannot find definition for import wasi_snapshot_preview1::path_open with type Func(FuncType { core: FuncType { params: [], results: [] } })` |

JS 為每個例項設定 4 MiB 堆、128 KiB 棧和 30 ms 中斷期限。WASM 每次呼叫補充 100,000 單位指令額度，單例項限制一塊 4 MiB 線性記憶體、一張最多 1,024 項的表，超限增長直接陷入錯誤。WASM 指令額度與牆鍾時間沒有固定換算。每次執行故障、拒絕請求或接受模擬請求後，測試都立即在**原宿主程序、原例項**重新整理一次，要求它提交有效天數。

允許域名為 `allowed.example`；宿主在解析 HTTPS 地址、核對主機和埠後才進入記憶體傳輸端。未宣告域名的排程次數增量必須為 0，允許域名必須為 1。檔案探針分別嘗試使用 JS 的檔案模組、匯入 WASI 檔案函式；兩者均未向外掛提供作業系統檔案控制代碼。本次沒有發公網請求，也沒有實現重定向、DNS 地址複核或生產檔案選擇器。故障演示覆蓋指令碼異常、指令耗盡和受限記憶體分配。引擎自身的原生崩潰、解析器漏洞或阻塞的宿主函式仍需獨立程序與宿主側限時兜底。

兩套 release 程式各啟動兩次。QuickJS 首次返回 38 天、上次值為空，重啟讀回“旅行”、2026-12-25、上次 38 天；WASM 首次返回 38 天、上次值為空，重啟讀回“旅行”、2026-12-25、上次 38 天。

## 作者與維護者要改什麼

- **倒計時原始碼。** [JavaScript 外掛](../../spike/plugins/countdown.js)和 [Rust/WASM 外掛](../../spike/plugins/countdown.rs)共享一份[樣例配置](../../spike/plugins/settings.json)。顯示文案、標題/日期輸入和儲存由宿主提供。實測行數按倉庫內非空原始碼行計算；故障探針單列，Rust 計入無需標準庫的入口和匯入宣告。
- **從健康設定拆一段。** 取現有 `src/extras.rs` 的喝水提醒數字控制元件，原呼叫 1 行，範圍 5–180 分鐘。生產設計把範圍、單位和設定歸屬放到清單，宿主繼續畫原控制元件。本驗證把日期差當作合成分鐘輸入，分別執行[指令碼版](../../spike/migration/interval.js)和 [Rust 版](../../spike/migration/interval.rs)，測上下界與原有儲存介面。兩者都實測 4 → 5、45 → 45、181 → 180。抽樣覆蓋範圍規則，完整喝水模組的通知排程、UI 和背景恢復未遷移。
- **依賴維護。** 現有中轉站指令碼使用 `rquickjs 0.8.1`，驗證沿用鎖檔案。WASM 使用可選 `wasmi 0.46.0`，關閉預設特性，僅啟用 std，不連結 WASI。查詢時兩專案均有 2026 年發行記錄：rquickjs 0.14.0（9 月 18 日）、wasmi 2.0.0（9 月 1 日）。釋出活動不能證明當前鎖定版本仍獲安全修復；正式接收社群程式碼前需評估升級，並復跑舊外掛原包。上游記錄見 [rquickjs](https://crates.io/crates/rquickjs/versions) 和 [wasmi](https://crates.io/crates/wasmi/versions)。
- **CI 與普通作者。** 兩套宿主均用專案原有 Windows Rust/MSVC release 構建。JS 作者改文字即可；Rust 外掛作者或重建其製品的 CI 需額外安裝 `wasm32-unknown-unknown` 並將源編為位元組碼。普通使用者安裝現成 WASM 包無需此工具鏈。測量指令碼另需 Python、psutil 及能建立原生視窗的 Windows 會話。宿主 SDK、許可權和舊包迴歸仍是兩種路線共有的維護工作。

## 本地複驗

在此分支倉庫根目錄開啟 PowerShell。預設構建不開啟驗證功能；下面分別構建並保留三份完整程式，每份使用同一份 Cargo.lock。

```powershell
$tc = '+stable-x86_64-pc-windows-msvc'
$triple = 'x86_64-pc-windows-msvc'
rustup target add wasm32-unknown-unknown --toolchain stable-x86_64-pc-windows-msvc
rustc $tc --target wasm32-unknown-unknown --crate-type cdylib -C opt-level=s -C panic=abort -C link-arg=-zstack-size=65536 -C strip=symbols spike/plugins/countdown.rs -o spike/plugins/countdown.wasm
foreach ($kind in 'base','js','wasm') {
    $features = @()
    if ($kind -ne 'base') { $features = @('--features', "sdk-$kind") }
    powershell -NoProfile -ExecutionPolicy Bypass -File spike/cargo-serial.ps1 build --locked --release --bin daozai --target $triple @features
    if ($LASTEXITCODE -ne 0) { throw "構建失敗：$kind" }
    Copy-Item "target/$triple/release/daozai.exe" "target/spike-$kind.exe"
}
powershell -NoProfile -ExecutionPolicy Bypass -File spike/cargo-serial.ps1 test --locked --lib --target $triple -- --test-threads=1
```

- **試用設定與重啟。** 執行 `./target/spike-js.exe --sdk-spike js ui`，把標題改為“發薪”，填入目標日期，點儲存。關閉視窗後重開，可核對標題、日期和上次顯示的天數。將檔名與引數裡的 `js` 一起改成 `wasm` 即可對照。體驗完整島體時可在退出既有島仔例項後執行 `./target/spike-js.exe --sdk-live js` 或 `./target/spike-wasm.exe --sdk-live wasm`；展開待辦頁看卡片，從待辦對應設定調引數。
- **複測與截圖。** 安裝 Python 的 `psutil` 後執行 `python -X utf8 spike/measure.py target/review-01`。每次指定一個新目錄，指令碼複製樣例供修改，測試設定、截圖和原始資料均寫到該目錄。兩次手工開啟驗證視窗預設共用臨時目錄下的 `daozai-sdk-spike/<引擎>/ui`；可用 `DAOZAI_SPIKE_DATA` 指向全新目錄，`DAOZAI_SPIKE_PLUGINS` 指向自己的樣例複製件。
- **迴歸。** 預設 release 構建成功；按任務指定命令執行現有庫測試，1280 項透過、0 項失敗，另有倉庫原標記忽略的 129 項。SDK 驗證單獨執行，不計入這 1280 項。

正式許可權和版本約定、建議值及待決定事項見 [SDK v1 設計評審稿](sdk-v1-design.md)。

### 重做本輪 CPU 取樣

從倉庫根目錄執行以下命令。第二個引數給一個全新的目錄。指令碼按順序啟動測試視窗和正常島體，用獨立資料目錄，結束時只關閉自己啟動的程序。

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File spike/cargo-serial.ps1 build --locked --release --features sdk-js,sdk-wasm --bin daozai --target x86_64-pc-windows-msvc
python -X utf8 spike/measure_cpu.py target/x86_64-pc-windows-msvc/release/daozai.exe target/cpu-review-new
```

## 升級 rquickjs 0.8.1 到 0.14.0 的影響

rquickjs 是島仔用 Rust 呼叫 QuickJS 的庫。核對了 0.14.0 的上游原始碼，記憶體限制、棧限制、中斷檢查以及把結果轉回 JSON 的介面仍在。需要一起核對三處呼叫：本地外掛的每次全新執行、執行環境驗證裡的宿主函式，以及正式版中轉站額度指令碼的響應提取。升級會同時替換底層 C 引擎、Windows 構建依賴和鎖檔案。現有介面名字相同，只能減少改程式碼的範圍，異常、超時、記憶體限額和字元轉換仍需執行驗證。[上游執行時實現](https://docs.rs/rquickjs-core/0.14.0/src/rquickjs_core/runtime/base.rs.html) · [上下文和 JSON 轉換](https://docs.rs/rquickjs-core/0.14.0/src/rquickjs_core/context/ctx.rs.html)

建議按中等改造成本、高驗證優先順序安排。正式接收社群程式碼前，在單獨分支升級，復跑兩個官方原包、額度提取、死迴圈、記憶體超限和拒絕訪問的用例，再比較預設版體積、冷啟動和十外掛負載。透過後切換並保留上一個可用版本以便回退。本輪依賴仍鎖定 0.8.1，0.14.0 的編譯和執行相容性留給升級分支實測。
