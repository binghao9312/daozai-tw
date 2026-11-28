<div align="center">

<img src="assets/daozai-logo.png" width="112" alt="島仔" />

# 島仔 · Daozai（臺灣在地化版）

**一座小島，裝下桌面日常。**

Windows 桌面資訊島，抬眼就能看訊息、音樂歌詞、日程、天氣、系統效能、無線裝置電量和 AI Usage。

[![最新版本](https://img.shields.io/github/v/release/binghao9312/daozai-tw?color=7955b8&label=最新版本)](https://github.com/binghao9312/daozai-tw/releases/latest)
[![Windows](https://img.shields.io/badge/Windows-10%20%2F%2011-0078D4)](#下載安裝)
[![開源許可](https://img.shields.io/badge/License-MIT-3cbf91)](LICENSE)
[![Rust 與 egui](https://img.shields.io/badge/Rust-egui-8b6ca8)](#從原始碼建置與參與開發)

**[下載 Windows 版](https://github.com/binghao9312/daozai-tw/releases/latest)** · [使用指南](docs/USAGE.md) · [更新紀錄](CHANGELOG.md) · [回報問題](https://github.com/binghao9312/daozai-tw/issues)

</div>

島仔是一款開源的 Windows 桌面小工具。平時收起在螢幕邊緣，滑鼠靠近就展開；切歌、看日程、複製驗證碼、記一條待辦，都能順手完成。小島裡的夥伴會眨眼、打盹、喝水，也會跟著音樂唱歌。

你可以選瀏海或膠囊，放在螢幕頂部、底部、左側或右側，只保留自己需要的功能。島仔以 Rust 和 egui 開發，不依賴 Electron。

本儲存庫是**臺灣在地化版**：介面為繁體中文；訊息提醒支援 **Discord 與 LINE**；音樂控制與歌詞支援 **YouTube Music、Spotify、Apple Music 與 LRCLIB**；郵件與日程支援 **Gmail 與 Google 日曆（含 `gws` OAuth、.ics 訂閱與 CalDAV）**；天氣可選**臺灣中央氣象署（CWA）**。

## Discord 與 LINE 有新訊息，看一眼島邊

- **Discord 與 LINE 未讀提醒**：收起時亮起圖示和紅點，展開後點選即可喚起對應主視窗；視窗最小化到系統匣時同樣可以喚起。
- **Discord 與 LINE 桌面版完整相容**：支援 Discord 標準版、PTB 與 Canary；LINE 桌面版支援系統通知與工作列閃動雙通道監聽及多帳號喚起。
- **預設隱藏通知內文**：開啟預覽後仍遮罩識別出的驗證碼。

開啟方式：**設定 → 通知**，並確認 Discord 或 LINE 桌面版已開啟 Windows 系統通知。

## 換個皮膚，也換個位置

![五款皮膚：經典、奶油、毛玻璃淺色、毛玻璃深色、懸浮雲；瀏海和膠囊兩種形態](docs/images/readme/appearance.webp)

**五款皮膚 × 兩種形態，自由搭配。** 經典（純黑）、奶油、毛玻璃·淺、毛玻璃·深和「懸浮雲」，都能搭配瀏海或膠囊。毛玻璃透出身後的桌面；懸浮雲隨專輯封面換色，光暈跟著滑鼠移動。

![頂部、左側和右側停靠，以及側邊收起與展開狀態](docs/images/readme/docking.webp)

- **四邊停靠**：頂部和底部橫向排列，底部向上展開，會跟隨自動隱藏的工作列。左右側邊收起為直式膠囊，滑鼠靠近後從螢幕邊緣展開。
- **大小與位置可調**：島體大小支援 80%–140%，上下停靠可左右移動，側邊可上下調整。展開後按住日期時間，可以切換停靠邊或把小島拖到另一塊螢幕（跨螢幕拖曳）。
- **OLED 像素偏移**（預設關閉）：收起靜止時沿停靠邊緩慢移動幾個像素，幫助減輕 OLED 靜態顯示留下的痕跡。
- **多螢幕與自動避讓**：跟隨主螢幕或固定到指定顯示器。前臺瀏覽器或自訂應用的視窗遮住小島時，小島會收成貼邊細線。切到外掛浮窗時，若名單裡的宿主視窗仍遮住小島，會繼續避讓；切到桌面時自動解除。
- **按習慣顯示**：支援極簡模式、12／24 小時制，以及功能頁面開關與拖動排序。

在 **設定 → 外觀／位置** 中分別調整皮膚、形態和停靠。島上單行歌詞支援頂部和底部停靠。

在 **設定 → 通用** 開啟「在截圖和錄影中隱藏島仔」後，桌面照常顯示小島，相容的截圖和錄影工具會略過它。該選項需要 Windows 10 2004 或更新版本。

## 外掛市集與 GPU 液態玻璃材質

透過外掛可為小島擴充功能、更換 GPU 外觀材質（例如液態玻璃）、增加功能頁，也能擴充頁面快捷切換與無線裝置相容包。

![島仔外掛市集，展示液態玻璃與各式功能外掛](docs/images/readme/plugin-market.webp)

可在外掛市集瀏覽並安裝**液態玻璃（GPU 材質）、我的日子、世界時鐘、便箋本、頁面快捷切換與無線裝置相容包**等外掛，也支援從本機匯入自製外掛。

## 聽歌時，歌詞就在抬眼處

![音樂播放控制、展開歌詞與收起狀態下的島上單行歌詞](docs/images/readme/music.webp)

播放、暫停、切歌、調節音量和拖動進度，都能在島上操作。展開看歌詞，也可以收起後只留一行歌詞，讓桌面繼續做自己的事。

- 透過 Windows 媒體工作階段（SMTC）讀取播放資訊，支援 **YouTube Music**（Chrome、Edge、Brave 網頁版，以及 YouTube Music 桌面版、Pear Desktop 等）、**Spotify** 與 **Apple Music**。
- 歌詞以 **LRCLIB** 為主要來源，免金鑰：先按歌名、歌手與時長精確查詢，找不到再模糊搜尋。
- 所有播放器都暫停時，控制按鈕仍指向**上一個播放來源**，不會跳到其他暫停中的播放器。

播放器需提供可用的媒體資訊；歌詞取決於歌曲中繼資料與 LRCLIB 的收錄情況，個別歌曲可能無法顯示。

## 日程、待辦和專注，放在一起

![日曆與會議安排、每週重複待辦、番茄專注與飲水提醒](docs/images/readme/daily.webp)

| 想做的事 | 島仔能幫你 |
| --- | --- |
| 看今天的安排 | 月曆、按日期瀏覽列表與當日時間軸，合併多個日曆和正式郵件邀請，提前提醒會議 |
| 記住每週的事 | 待辦支援單次提醒、每週指定日期重複或每天重複；下一次到期時重新列為待辦 |
| 專心做一件事 | 專注與休息計時，收起時也能檢視進度 |
| 記得喝水 | 自訂每日目標、單次飲水量、提醒間隔與時段，記錄錯誤可復原 |

日曆可接入 **Google 日曆（`gws` OAuth、.ics 私密網址或 CalDAV）、iCloud、自訂 CalDAV（支援 Basic 與 Digest 認證）和 Exchange ActiveSync**，也能匯入 `.ics` 檔案。帳號下有多個日曆時預設全部匯入，可在設定的「日程」分頁自行取消勾選不要的。相同日程合併去重；支援全天、跨天和重複日程。

日程支援切換「日曆／列表」按日期瀏覽，月曆可檢視農曆日期；新建本機日程時可直接選日期和時間。在 **設定 → 通用** 可把西曆、農曆或兩者一起放到收起的小島上常駐顯示。

本機新建或匯入的日程儲存在本機；遠端日曆為唯讀同步。程式結束、電腦關機或睡眠期間無法持續提醒。

## 檔案先放島上，剛複製的字也能找回

![檔案置物架與剪貼簿歷史：拖入檔案、重新複製文字、固定常用內容](docs/images/readme/shelf.webp)

**檔案置物架**：拖入檔案臨時收集，點選開啟、定位原檔案，或拖出到其他應用。移除紀錄不會刪除原檔案。

**文字剪貼簿**：找回最近複製的 30 則文字，點一下重新複製，常用內容可以固定。歷史儲存在本機，重新啟動後仍可檢視；可在 **設定 → 置物 → 剪貼簿** 中關閉。密碼管理器標記為敏感的內容不記錄。

在置物架或剪貼簿頁點選「保持展開」，滑鼠移開後面板仍會留在桌面，方便連續拖放或複製。

## 驗證碼少切一次視窗，郵件也能直接讀

![驗證碼大卡點選複製與郵件內文閱讀](docs/images/readme/mail.webp)

連線多個信箱，在島上檢視來信、識別驗證碼並點選複製。郵件支援內文閱讀與獨立全文視窗，網頁連結交給預設瀏覽器開啟；正式日曆邀請可進入日程。支援已讀／未讀切換、全部已讀、移到垃圾桶及還原；預設僅在本機整理，可在郵件設定中開啟「同步郵件操作到信箱」。

支援 **Gmail（`gws` OAuth 或應用程式密碼）、iCloud 和自訂 IMAP**，並提供 Gmail 分類篩選（重要＋主要／僅重要／全部）。驗證碼可設定在 30／60／300 秒後自動隱藏，涵蓋列表、內文與通知；主動檢視後會再次隱藏。

- 在 **設定 → 郵件** 開啟「僅提醒驗證碼郵件」，一般來信照常收取，可在郵件列表裡檢視。
- 開啟「驗證碼高亮」後，可以再打開「避讓時彈出驗證碼」。小島自動避讓時，新驗證碼也會短暫顯示為橫幅，點選即可複製。
- Gmail IMAP 收信可按需開啟「使用 Windows 手動代理」。

## AI 還剩多少額度，抬眼就知道

![AI Usage 面板：Codex 額度、WorkBuddy 積分與 DeepSeek 餘額](docs/images/readme/ai-quota.webp)

支援 **Codex、Claude、Antigravity、Gemini、Kimi、Grok Bot、GLM Coding Plan、WorkBuddy、DeepSeek、Kiro、OpenCode Go、MiniMax Coding Plan 與自訂中轉站**。

訂閱額度、重置時間、方案積分與 API 餘額，按服務展示。多個帳號可分別命名、選擇配色，常用帳號直接放在收起的小島上。

- **Antigravity**：讀取已經登入的官方 CLI 帳號額度。請先在官方 CLI 中登入，再在島仔新增來源。
- **Claude**：只讀取桌面版本機用量歷史與快取，或接收 Claude Code 官方狀態列輸出；島仔不使用 Claude 登入權杖，也不請求 Claude 額度介面。資料隨官方用戶端使用更新，桌面版快取有效時自動顯示重置時間，讀取不到時顯示未知。
- **Gemini**：支援 Chrome 144+ 原生授權連線，讀取官網的 5 小時與每週額度，無需擴充功能。先在 Chrome 登入 Gemini，首次在 `chrome://inspect/#remote-debugging` 開啟連線，回島仔點選連線並在 Chrome 允許授權；工作階段加密儲存在本機，之後獨立重新整理。進階設定保留手動 Cookie 連線。
- **Kiro**：只讀識別 Kiro 登入快取並驗證使用者，顯示方案、有效試用與贈送及加購點數與明細，超額上限單獨顯示；支援美國東部和歐洲中部區域。不自動續期，登入過期時請在 Kiro 中重新登入。
- **GLM Coding Plan / ZCode**：填寫 Coding Plan 方案 Key 查詢額度；本機 ZCode 舊連線可在 AI Usage 設定中重新連線。
- **WorkBuddy**：檢視剩餘積分；優先識別本機用戶端登入，也可在預設瀏覽器完成授權。
- **DeepSeek / OpenCode Go / MiniMax Coding Plan**：使用方案或 API 金鑰連線檢視帳戶餘額與額度。
- **中轉站**：自動識別通用餘額、New API 和 Sub2API，保留 One API 相容計費介面；New API 可用使用者 Token 查詢帳戶餘額。進階設定支援貼上 CC Switch 的 `request` / `extractor` 自訂查詢腳本，腳本與憑據加密儲存在本機，支援選擇彩色圖示及連線本機 HTTP 服務（`localhost`、`127.0.0.1` 或 `[::1]`）。

連線方式、可用欄位與帳號訂閱有關；請求失敗或登入過期時，以對應服務的官方頁面為準。

## 出門前先看一眼天氣

![經典皮膚的天氣實況與七日預報實機截圖](docs/images/readme/weather-overview.webp)

![經典皮膚的日出日落實機截圖](docs/images/readme/weather-sunrise-sunset.webp)

天氣頁顯示當前實況與未來七天預報：溫度、天氣現象、體感、濕度、風速、日出日落時間，以及每天的最高／最低溫和降水機率。

- **資料來源**：預設使用 **Open-Meteo**（免費、無需金鑰）。也可以在 **設定 → 天氣** 改用 **臺灣中央氣象署（CWA）**：到 [CWA OpenData 申請授權碼](https://opendata.cwa.gov.tw/user/authkey)，填入後即可；授權碼儲存在 Windows 憑據管理器。
- **城市**：支援臺灣 22 縣市，預設優先高雄市、臺南市、臺北市。也可以輸入城市名，按 Enter 或點「重新整理天氣」後生效。
- **定位**：預設按目前網路出口自動定位，主服務失敗時嘗試備用服務；點「自動定位」可清除手動城市。
- **重新整理頻率**：Open-Meteo 每 15 分鐘自動更新；CWA 每小時更新，失敗後 30 分鐘重試。同一城市請求間隔至少 30 秒，失敗後至少 2 分鐘；關閉天氣模組後停止後續自動查詢。
- 結果快取在本機：斷線時繼續顯示上次的資料，並用橘色標出更新時間。
- 島收起時常駐欄預設在時間後面顯示天氣圖示和目前溫度（如 `🌧 9°`），點它直接進天氣頁；可在「頁面管理 → 常駐排列」中獨立拖動天氣，在「狀態元件」中單獨關閉常駐天氣，天氣頁仍可使用。

## 系統效能與無線裝置電量，抬眼就能看

![系統效能總覽，右側為無線裝置實機截圖，展示藍牙耳機和鍵盤上報的電量](docs/images/readme/device-status.webp)

- **系統效能**：可檢視 CPU、顯示卡、記憶體、磁碟和網路。展開後點對應指標看詳情，也能把常看的指標和即時網速留在收起的小島上。在 **設定 → 頁面管理** 開啟系統效能頁，再到「系統效能」選擇常駐內容。
- **無線裝置電量**：可檢視藍牙裝置的電量和連線狀態，以及已識別的 2.4G USB 接收器（含 Logitech HID++、CompX 等協議）的連線與電量狀態。最多可選兩台裝置常駐島上，未上報電量時顯示連線狀態；支援上報電量的裝置可設定低電量提醒，也能透過外掛市集安裝無線裝置相容包。

## 還有這些順手的小功能

電源狀態、電腦電量、網路變化、音量、大寫鎖定和輸入語言，都能在小島上提示。通知、藍牙監聽與不常用的功能頁可以按需關閉。

相容渲染下，滑鼠懸停展開、移開收起和滾輪翻頁的過渡更順滑；切頁時頂欄和翻頁箭頭的位置也更穩定。

## 下載安裝

前往 **[最新正式版](https://github.com/binghao9312/daozai-tw/releases/latest)**，按使用習慣選擇：

| 下載檔案 | 使用方式 |
| --- | --- |
| `Daozai-Setup-v版本號-x64.exe` | **推薦**。雙擊安裝，可選擇安裝位置、桌面捷徑和開機自動啟動 |
| `Daozai-v版本號-windows-x64.zip` | 免安裝。完整解壓後執行 `daozai.exe`，使用者資料仍儲存在應用資料目錄 |
| `SHA256SUMS.txt` | 下載驗證，可用 PowerShell `Get-FileHash -Algorithm SHA256` 比對 |

首次安裝預設建立桌面捷徑、不開機自動啟動。安裝後從小島或系統匣開啟設定，選擇需要的功能和連線。

**更新**：設定 → 關於 → 檢查更新。自動更新提示集中在啟動時，稍晚查到的版本可在「關於」檢視；支援應用內下載、驗證後重新啟動更新，也可從發布頁面下載覆蓋安裝；升級保留原設定和資料，解除安裝同樣保留使用者資料。需要回報問題時，可從設定使用「收集島仔診斷」產生診斷 ZIP 檔。

**系統**：Windows 10／11 x64。預設使用 OpenGL，初始化失敗時自動嘗試 Direct3D 12。Windows 11 已進行本機實測，Windows 10、不同顯示卡及多螢幕組合仍需更多回饋。暫不提供 macOS、Linux 或 ARM64 版本的發行套件。

目前程式未做商業程式碼簽章，Windows 可能提示未知的發行者；請核對儲存庫來源與檔案雜湊值。更多操作見 [使用指南](docs/USAGE.md)。

<details>
<summary><b>連線服務之前，需要準備什麼？</b></summary>

| 類型 | 支援入口 | 需要準備 |
| --- | --- | --- |
| 信箱 | Gmail（`gws` OAuth 或 IMAP）、iCloud、自訂 IMAP | 使用 `gws` 登入，或啟用 IMAP 並填寫應用程式密碼；自訂服務可填寫伺服器、連接埠與登入使用者名稱 |
| 日曆 | Google 日曆（`gws` OAuth、.ics 私密網址或 CalDAV）、iCloud、CalDAV（Basic／Digest）、Exchange ActiveSync | 使用 `gws` 登入、貼上 `.ics` 訂閱網址，或提供日曆同步憑據與伺服器位址 |
| AI Usage | Codex、Claude、Antigravity、Gemini、Kimi、Grok Bot、GLM Coding Plan、WorkBuddy、DeepSeek、Kiro、OpenCode Go、MiniMax Coding Plan | 對應用戶端／CLI 登入、獨立授權或 API 金鑰；具體以設定中的連線入口為準 |

iCloud、CalDAV、Exchange 的可用性與伺服器端設定、權限和相容性有關。

</details>

<details>
<summary><b>資料與隱私</b></summary>

- 設定、待辦、本機日程、飲水紀錄、剪貼簿歷史、置物路徑與連線中繼資料儲存在 `%APPDATA%\Daozai`。
- 信箱和日曆密碼、CWA 授權碼、API 金鑰儲存在 Windows 憑據管理器；獨立 Gemini、WorkBuddy 工作階段使用 Windows DPAPI 加密。
- Discord 與 LINE 提醒依賴系統通知權限與本機工作列事件；預設隱藏通知內文。
- 系統效能與無線／藍牙／2.4G 裝置電量資訊皆在本機讀取，不會上傳。
- 讀取已有 AI 用戶端或 CLI 登入時不回寫原用戶端設定。不要把授權碼、Cookie、API 金鑰或登入 JSON 上傳到 Issue。
- 信箱只讀取收件匣，不讀取垃圾郵件資料夾；郵件內文只在程式執行期間用於顯示和識別。
- 島仔沒有自建的郵件或日程上傳後台；開啟連網功能後，會連線至對應服務供應商與歌詞服務。
- 天氣預設用城市名或定位得到的經緯度查詢 Open-Meteo；選用 CWA 時使用授權碼查詢臺灣中央氣象署。自動定位透過 `ipwho.is`，失敗時嘗試 FreeIPAPI，不讀取帳號資訊。最近一次天氣結果快取在 `%APPDATA%\Daozai\weather-cities.json`；本機連線診斷不記錄 IP、座標或代理憑據，不會自動上傳。
- 開啟外掛市集時會載入外掛目錄與圖示；下載與收藏統計僅使用隨機產生的本機安裝識別碼與該外掛操作紀錄，不含本機設定或帳號資訊。

完整說明見 [隱私與安全](docs/PRIVACY.md)。

</details>

<details>
<summary id="從原始碼建置與參與開發"><b>從原始碼建置與參與開發</b></summary>

需要 Rust stable、MSVC C++ 建置工具和 Windows SDK。

```powershell
rustup default stable-x86_64-pc-windows-msvc
cargo build --locked --release --bin daozai
.\target\release\daozai.exe
```

執行測試及打包：

```powershell
cargo test --locked --all-targets --features record -- --test-threads=1
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\package.ps1
```

測試以單一執行緒執行，以隔離使用行程環境變數的資料目錄測試。記憶體較少的電腦可設定 `$env:CARGO_BUILD_JOBS = "1"`。打包需要 NSIS 3，可透過 `-NsisCompiler` 指定 `makensis.exe`。

專案結構、介面預覽與貢獻方式見 [開發指南](CONTRIBUTING.md)。

</details>

## 開源與致謝

島仔原創程式碼採用 [MIT License](LICENSE)。本儲存庫是臺灣在地化分支，基於原始開源專案修改，原作者版權宣告保留在 LICENSE 中；本分支不提供原專案的下載、更新或贊助入口。Rust 相依套件、vendored 程式碼、第三方圖示及品牌標誌沿用各自的授權或權利宣告；MIT 不授予任何服務商標的使用權，也不代表官方合作或認證。詳見 [第三方宣告](THIRD_PARTY_NOTICES.txt) 和 [相依性說明](docs/DEPENDENCIES.md)。

「懸浮雲」皮膚作者：啵（[@hanhb123](https://github.com/hanhb123)）。感謝 egui／eframe、Rust 社群，以及提供參考與素材的開源專案。

## 感謝支援

喜歡這個分支的話，歡迎到 [binghao9312/daozai-tw](https://github.com/binghao9312/daozai-tw) 點一個 **Star**，也歡迎回報問題與建議。
