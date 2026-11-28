//! 系統媒體會話（SMTC）讀取：Windows 10/11 的“正在播放”。
//! 與原工具使用同一套 API（GlobalSystemMediaTransportControlsSessionManager）。

#[path="apple_music.rs"]
mod apple_music;
#[cfg(windows)]
// NetEase 私有日誌讀取已移出音源流程；播放控制仍使用 control()，其餘保留以便日後回退。
#[allow(dead_code)]
#[path="netease_playback.rs"]
mod netease_playback;
#[cfg(windows)]
#[path="bodian.rs"]
pub(crate) mod bodian;
#[cfg(windows)]
#[path="kuwo.rs"]
pub(crate) mod kuwo;
#[cfg(windows)]
#[cfg(windows)]
#[path="kugou_control.rs"]
mod kugou_control;
#[cfg(windows)]
#[path="player_seek.rs"]
mod player_seek;
#[cfg(windows)]
#[path="player_process.rs"]
pub(crate) mod player_process;
#[cfg(windows)]
#[path="browser_tab.rs"]
mod browser_tab;
#[cfg(windows)]
#[path="music_log.rs"]
pub(crate) mod music_log;
#[cfg(windows)]
#[path="music_compat.rs"]
pub(crate) mod music_compat;

#[cfg(windows)]
#[path="music_gaps.rs"]
mod music_gaps;

#[cfg(windows)]
#[path="cover_search.rs"]
mod cover_search;

use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MediaKind {
    Music,
    Video,
    #[default]
    Unknown,
}

#[derive(Clone, Debug, Default)]
pub struct NowPlaying {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub source: String,
    pub song_id: Option<u64>,
    pub playing: bool,
    pub position: f64,
    /// 播放位置的取樣時刻，避免封面讀取和執行緒交接消耗歌詞提前量。
    pub sampled_at: Option<std::time::Instant>,
    /// 播放事件的 UTC 毫秒，用於比較系統會話與本機日誌的新舊。
    pub event_time_ms: Option<u64>,
    pub duration: f64,
    pub artwork: Option<Arc<eframe::egui::ColorImage>>,
    pub playback_type: MediaKind,
    /// 當前播放器在 Windows 音量混合器中的音量與靜音狀態。
    pub volume: Option<(u32,bool)>,
}

impl NowPlaying {
    pub fn kind(&self)->MediaKind {
        if self.title.trim().is_empty(){return MediaKind::Unknown;}
        if self.playback_type==MediaKind::Video {return MediaKind::Video;}
        // 部分瀏覽器把所有媒體都上報為音樂，補充識別明確的影片頁面標題。
        let title=self.title.trim().to_lowercase();
        if [" - 抖音"," - youtube","_哔哩哔哩_bilibili"," - 哔哩哔哩"].iter().any(|suffix|title.ends_with(suffix)) {
            return MediaKind::Video;
        }
        let source=self.source.to_lowercase();
        if YTMUSIC_WEB_APP_SOURCES.contains(&source.as_str()){return MediaKind::Music;}
        if (matches!(source.as_str(),"kugou"|"kugou.exe"|"cloudmusic.exe"|"汽水音乐"|"sodamusic.exe"|"kwmusic.exe"|"bodian_pc.exe") || is_spotify(&source) || is_ytmusic(&source) || is_qqmusic(&source) || apple_music::is_source(&source)) && self.playback_type==MediaKind::Music{return MediaKind::Music;}
        if ["chrome","msedge","firefox","brave","opera"].iter().any(|name|source.contains(name)) {
            let album=self.album.trim().to_lowercase();
            if ["youtube","bilibili","抖音","哔哩哔哩"].contains(&album.as_str()){return MediaKind::Video;}
            // YouTube Music 網頁版的自動生成歌手頻道以 " - Topic" 結尾，與普通影片作者區分開。
            if album.contains("youtube music") || source.contains("youtube") || (is_ytmusic_source(&source) && self.artist.trim().to_lowercase().ends_with(" - topic")) {
                return MediaKind::Music;
            }
            // 影片作者也可能被放進 Artist；瀏覽器缺少專輯訊息時不自動認作歌曲。
            if album.is_empty(){return MediaKind::Unknown;}
        }
        if self.artist.trim().is_empty(){MediaKind::Unknown}else{MediaKind::Music}
    }

    pub fn is_music(&self)->bool {self.kind()==MediaKind::Music}
}

type ArtworkRequest=(String,Box<dyn FnOnce()->Option<Vec<u8>>+Send>);
struct ArtworkWorker {
    requests:std::sync::mpsc::Sender<ArtworkRequest>,
    results:std::sync::mpsc::Receiver<(String,Option<Vec<u8>>)>,
}
impl ArtworkWorker {
    fn start()->Option<Self>{
        let (requests,rx)=std::sync::mpsc::channel::<ArtworkRequest>();
        let (tx,results)=std::sync::mpsc::channel();
        crate::resources::ARTWORK.spawn(move||{
            let _apartment=init_winrt();
            while let Ok((key,load))=rx.recv(){if tx.send((key,load())).is_err(){break;}}
        })?;
        Some(Self{requests,results})
    }
}

#[derive(Default)]
struct ArtworkCache {
    #[cfg(windows)]
    system:Option<(NowPlaying,std::time::Instant)>,
    #[cfg(windows)]
    manager:Option<windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager>,
    chromium_shadows:ChromiumShadows,
    /// 系統事件通知與當前登記狀態。
    #[cfg(windows)]
    events:Option<MediaEvents>,
    key: String,
    bytes: Vec<u8>,
    image: Option<Arc<eframe::egui::ColorImage>>,
    worker: Option<ArtworkWorker>,
    pending: bool,
    next_poll: Option<std::time::Instant>,
    /// 連續讀到同一張封面的次數；穩定後放慢複查，每次複查都要向播放器發 3 個系統請求並讀出整張圖。
    unchanged: u8,
}

impl ArtworkCache {
    fn clear(&mut self,keep_manager:bool){
        let worker=self.worker.take();let pending=self.pending;
        #[cfg(windows)] let (manager,events)=if keep_manager{(self.manager.take(),self.events.take())}else{(None,None)};
        #[cfg(not(windows))] let _=keep_manager;
        *self=Self{worker,pending,..Default::default()};
        #[cfg(windows)] {self.manager=manager;self.events=events;}
    }
    #[cfg(windows)]
    fn system_result(&mut self,result:Result<Option<NowPlaying>,()>,now:std::time::Instant)->Option<NowPlaying>{
        match result {
            Ok(media)=>{self.system=media.clone().map(|media|(media,now));media},
            Err(())=>self.system.as_ref().filter(|(_,at)|now.duration_since(*at)<=Duration::from_secs(2)).map(|(media,_)|media.clone()),
        }
    }
    fn poll(&mut self,key:String,load:impl FnOnce()->Option<Vec<u8>>+Send+'static)->Option<Arc<eframe::egui::ColorImage>> {
        self.poll_at(key,load,std::time::Instant::now())
    }
    fn poll_at(&mut self,key:String,load:impl FnOnce()->Option<Vec<u8>>+Send+'static,now:std::time::Instant)->Option<Arc<eframe::egui::ColorImage>> {
        self.get(key.clone(),||None);
        if let Some(worker)=&self.worker {
            match worker.results.try_recv() {
                Ok((loaded,bytes))=>{
                    self.pending=false;
                    if loaded==key {self.get(key.clone(),||bytes);}
                },
                Err(std::sync::mpsc::TryRecvError::Disconnected)=>{self.worker=None;self.pending=false;},
                Err(std::sync::mpsc::TryRecvError::Empty)=>{},
            }
        }
        // 最多一個封面讀取任務；舊任務結束後只採納當前歌曲的結果。
        if !self.pending && self.next_poll.is_none_or(|at|now>=at) {
            let interval=match (&self.image,self.unchanged) {(None,_)=>500,(Some(_),0..=2)=>2000,(Some(_),_)=>30_000};
            self.next_poll=Some(now+Duration::from_millis(interval));
            if self.worker.is_none(){self.worker=ArtworkWorker::start();}
            if let Some(worker)=&self.worker{self.pending=worker.requests.send((key,Box::new(load))).is_ok();}
        }
        self.image.clone()
    }
    fn get(&mut self, key:String, load:impl FnOnce()->Option<Vec<u8>>)->Option<Arc<eframe::egui::ColorImage>> {
        if self.key!=key {self.key=key;self.bytes.clear();self.image=None;self.next_poll=None;self.unchanged=0;}
        // 封面可能晚於歌名更新；每次檢查內容，只在圖片變化時重新解碼。
        if let Some(bytes)=load() {
            if bytes==self.bytes {self.unchanged=self.unchanged.saturating_add(1);}
            else {
                self.unchanged=0;
                if let Some(image)=decode_artwork(&bytes) {
                    if self.image.as_deref()!=Some(&image){self.image=Some(Arc::new(image));}
                }
                self.bytes=bytes;
            }
        }
        self.image.clone()
    }
}

fn decode_artwork(bytes:&[u8])->Option<eframe::egui::ColorImage> {
    let decoded=(||{
        if bytes.len()>8*1024*1024{return None;}
        let mut reader=image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?;
        let mut limits=image::Limits::default();limits.max_image_width=Some(4096);limits.max_image_height=Some(4096);limits.max_alloc=Some(64*1024*1024);
        reader.limits(limits);reader.decode().ok()
    })();
    let Some(decoded)=decoded else{crate::resources::REJECTED_DATA.fetch_add(1,std::sync::atomic::Ordering::Relaxed);return None;};
    let image=decoded.thumbnail(256,256).to_rgba8();
    Some(eframe::egui::ColorImage::from_rgba_unmultiplied([image.width() as usize,image.height() as usize],image.as_raw()))
}

#[cfg(windows)]
fn media_result<T:windows::core::RuntimeType+'static>(start:impl FnOnce()->windows::core::Result<windows::Foundation::IAsyncOperation<T>>)->Option<T>{
    media_result_in(&crate::resources::ASYNC,start)
}

/// 封面請求單獨計數：播放器的封面介面卡住時，最多佔滿封面自己的名額，不影響歌名、進度和播放控制。
#[cfg(windows)]
fn artwork_result<T:windows::core::RuntimeType+'static>(start:impl FnOnce()->windows::core::Result<windows::Foundation::IAsyncOperation<T>>)->Option<T>{
    media_result_in(&crate::resources::ASYNC_ARTWORK,start)
}

#[cfg(windows)]
fn media_result_in<T:windows::core::RuntimeType+'static>(lane:&'static crate::resources::Lane,start:impl FnOnce()->windows::core::Result<windows::Foundation::IAsyncOperation<T>>)->Option<T>{
    // 必須在建立 WinRT 請求之前佔用名額；超時請求保留到確認終止。
    thread_local!{static RETRY_AT:std::cell::Cell<Option<std::time::Instant>>=const{std::cell::Cell::new(None)};}
    let now=std::time::Instant::now();
    if RETRY_AT.with(|at|at.get().is_some_and(|at|now<at)){return None;}
    crate::resources::PENDING.reap(now);
    let lease=lane.acquire()?;
    let operation=match start(){Ok(operation)=>operation,Err(_)=>{RETRY_AT.with(|at|at.set(Some(now+Duration::from_secs(2))));return None;}};
    let start=std::time::Instant::now();
    while !operation.Status().is_ok_and(|status|status!=windows::Foundation::AsyncStatus::Started){
        if start.elapsed()>=Duration::from_millis(500){
            let _=operation.Cancel();
            crate::resources::TIMEOUTS.fetch_add(1,std::sync::atomic::Ordering::Relaxed);
            let after=std::time::Instant::now()+Duration::from_secs(30);
            RETRY_AT.with(|at|at.set(Some(after)));
            crate::resources::PENDING.retain(lease,move||operation.Status().is_ok_and(|status|status!=windows::Foundation::AsyncStatus::Started) && operation.Close().is_ok(),after);
            return None;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let result=operation.GetResults().ok();let _=operation.Close();result
}

#[cfg(windows)]
fn read_artwork(props:&windows::Media::Control::GlobalSystemMediaTransportControlsSessionMediaProperties)->Option<Vec<u8>> {
    use windows::core::Interface;
    use windows::Storage::Streams::DataReader;
    let stream=artwork_result(||props.Thumbnail()?.OpenReadAsync())?;
    let size=stream.Size().ok()?;
    if size==0 || size>8*1024*1024 {return None;}
    let reader=DataReader::CreateDataReader(&stream.GetInputStreamAt(0).ok()?).ok()?;
    let count=artwork_result::<u32>(||reader.LoadAsync(size as u32)?.cast())?;
    if count!=size as u32 {return None;}
    let mut bytes=vec![0;count as usize];
    reader.ReadBytes(&mut bytes).ok()?;
    Some(bytes)
}

/// YouTube Music 常見的 SourceAppUserModelId：Chrome / Edge / Brave 的 PWA 與分頁，以及原生或第三方客戶端。
/// 瀏覽器分頁在系統媒體會話裡的來源名沒有 `.exe`（實測是「Chrome」），兩種寫法都列入。
pub(crate) const YTMUSIC_SOURCE_IDS:&[&str]=&["chrome.exe","msedge.exe","brave.exe","chrome","msedge","brave","ytm-rs.exe","youtube music desktop app","pear desktop"];

/// Chromium 系瀏覽器分頁的 YouTube Music 狀態：在位、掃描中或已不在。
#[derive(Debug,Clone,Copy,PartialEq,Eq)]
pub(crate) enum TabPresence { Active, Pending, Absent }

/// Chromium 系瀏覽器的一般分頁對應到執行檔名（不含 `Chrome._crx_<id>` 這種應用程式視窗）。
pub(crate) fn chromium_browser_key(source:&str)->Option<&'static str> {
    match source.to_ascii_lowercase().as_str() {
        "chrome"|"chrome.exe"=>Some("chrome.exe"),
        "msedge"|"msedge.exe"=>Some("msedge.exe"),
        "brave"|"brave.exe"=>Some("brave.exe"),
        "opera"|"opera.exe"=>Some("opera.exe"),
        "vivaldi"|"vivaldi.exe"=>Some("vivaldi.exe"),
        _=>None,
    }
}

fn is_chromium_tab_source(source:&str)->bool {
    chromium_browser_key(source).is_some()
}

/// YouTube Music 桌面版（Chrome 應用程式）在系統媒體會話中的 SourceAppUserModelId，已全部小寫。
/// 會話名與開始功能表捷徑的 app-id（cinhimbnkkaeohfgghhklpknlkffjgod）不完全一致，兩種寫法都列入。
/// 這類會話不帶「YouTube Music」專輯名，也常回報未知的播放類型，所以不能只靠瀏覽器的分頁規則判斷。
pub(crate) const YTMUSIC_WEB_APP_SOURCES:&[&str]=&["chrome._crx_cinhimbnkkghhklpknlkffjgod","chrome._crx_cinhimbnkkaeohfgghhklpknlkffjgod"];

/// 是否屬於 YouTube Music 的音源（含瀏覽器）。瀏覽器只憑來源名不足以判定歌曲，呼叫方還需看標題與歌手。
pub(crate) fn is_ytmusic_source(source:&str)->bool {
    let s=source.to_ascii_lowercase();
    YTMUSIC_SOURCE_IDS.contains(&s.as_str()) || YTMUSIC_WEB_APP_SOURCES.contains(&s.as_str()) || is_ytmusic(&s)
}

pub(crate) fn is_ytmusic(source:&str)->bool {
    let s=source.to_ascii_lowercase();
    s.contains("ytm-rs") || s.contains("youtube music") || s.contains("peardesktop") || s.contains("pear desktop")
}

/// QQ 音樂在系統媒體會話裡的身份名：22.76 及以前是 `QQMusic.exe`，22.82 起改為 `Tencent.QQMusic`。
/// 進度拖動、音量都要認出它；會話查詢仍用原始身份名。
pub(crate) fn is_qqmusic(source:&str)->bool {
    matches!(source.to_ascii_lowercase().as_str(),"qqmusic"|"qqmusic.exe"|"tencent.qqmusic")
}

/// Spotify（含桌面版、Microsoft Store 版 AUMID）。
pub(crate) fn is_spotify(source:&str)->bool {
    let lower=source.trim().to_ascii_lowercase();
    matches!(lower.as_str(),"spotify"|"spotify.exe") || lower.starts_with("spotifyab.spotifymusic_")
}

pub type Shared = Arc<Mutex<NowPlaying>>;

pub fn shared() -> Shared {
    Arc::new(Mutex::new(NowPlaying::default()))
}

fn choose_media(system:Option<NowPlaying>,native:Option<NowPlaying>)->Option<NowPlaying>{
    if let (Some(system),Some(native))=(&system,&native){
        if system.source.eq_ignore_ascii_case("cloudmusic.exe") && native.source.eq_ignore_ascii_case("cloudmusic.exe"){
            // SMTC 與網易雲日誌的歌手分隔符、合唱署名寫法不同；按規範化後的歌名與歌手集合判斷，避免同一首歌丟失 song_id。
            // 系統會話常只報主藝人（如「雄之助」對「雄之助、WaMi」），署名一方包含另一方也算同一首（#202）。
            let same=crate::lyrics::song_relation(&system.title,&system.artist,&native.title,&native.artist).is_some();
            let newer=match (native.event_time_ms,system.event_time_ms){(Some(n),Some(s))=>Some(n>s),_=>None};
            let use_native=newer.unwrap_or(same && system.playing==native.playing);
            let mut media=if use_native{native.clone()}else{system.clone()};
            if same {
                let fallback=if use_native{system}else{native};
                if media.artist.is_empty(){media.artist=fallback.artist.clone();}
                if media.duration<=0.0{media.duration=fallback.duration;}
                if media.song_id.is_none(){media.song_id=fallback.song_id;}
                if media.artwork.is_none(){media.artwork=system.artwork.clone().or_else(||native.artwork.clone());}
            }
            return Some(media);
        }
    }
    if system.as_ref().is_some_and(|m|m.playing && m.is_music()){system}
    else if native.as_ref().is_some_and(|m|m.playing && m.is_music()){native}
    else if system.as_ref().is_some_and(NowPlaying::is_music){system}
    else{native.or(system)}
}

fn media_rank(media:&NowPlaying)->u8{
    match (media.is_music(),media.playing){(true,true)=>0,(true,false)=>1,(false,true)=>2,_=>3}
}

/// 同一個 Chromium 瀏覽器只註冊一個系統媒體會話；若正在播網頁版 YouTube Music 的同時點擊別的分頁播放源，
/// 系統會話會立刻被該分頁蓋掉。保留這份陰影並在背景分頁仍顯示歌名時沿用，直到分頁暫停、關閉或曲目超過時長。
const SHADOW_PENDING_GRACE:Duration=Duration::from_secs(2);
const SHADOW_END_MARGIN_SECS:f64=5.0;

#[derive(Clone,Debug)]
struct ChromiumShadow {
    raw_title: String,
    media: NowPlaying,
    confirmed_at: std::time::Instant,
    active: bool,
}
impl ChromiumShadow {
    fn expired(&self,now:std::time::Instant)->bool {
        if self.media.duration<=0.0{return false;}
        let elapsed=self.media.sampled_at.map_or(0.0,|at|now.saturating_duration_since(at).as_secs_f64());
        self.media.position+elapsed>self.media.duration+SHADOW_END_MARGIN_SECS
    }
}

#[derive(Default)]
struct ChromiumShadows(std::collections::HashMap<&'static str,ChromiumShadow>);
impl ChromiumShadows {
    fn prune_missing(&mut self,present_browsers:&[&'static str]) {
        self.0.retain(|browser,_|present_browsers.contains(browser));
    }
    fn remember_live(&mut self,media:&NowPlaying,raw_title:&str,now:std::time::Instant) {
        let Some(browser)=chromium_browser_key(&media.source) else {return;};
        if media.is_music() && media.playing {
            self.0.insert(browser,ChromiumShadow{raw_title:raw_title.to_string(),media:media.clone(),confirmed_at:now,active:false});
        } else if media.is_music() {
            self.0.remove(browser);
        }
    }
    fn resolve(&mut self,media:NowPlaying,now:std::time::Instant,check_tab:impl FnOnce(&str,&str,bool)->TabPresence)->(NowPlaying,bool) {
        if media.is_music() {
            if !media.playing {
                if let Some(browser)=chromium_browser_key(&media.source) {self.0.remove(browser);}
            }
            return (media,false);
        }
        let Some(browser)=chromium_browser_key(&media.source) else {return (media,false);};
        let Some(shadow)=self.0.get_mut(browser) else {return (media,false);};
        if shadow.expired(now) {self.0.remove(browser);return (media,false);}
        let wait=!shadow.active;
        match check_tab(&shadow.media.source,&shadow.raw_title,wait) {
            TabPresence::Active=>{
                shadow.confirmed_at=now;
                shadow.active=true;
                (shadow.media.clone(),true)
            }
            TabPresence::Pending=>{
                if now.saturating_duration_since(shadow.confirmed_at)<=SHADOW_PENDING_GRACE {
                    shadow.active=true;
                    (shadow.media.clone(),true)
                } else {
                    self.0.remove(browser);
                    (media,false)
                }
            }
            TabPresence::Absent=>{
                self.0.remove(browser);
                (media,false)
            }
        }
    }
}

/// 會話選擇鍵：音樂永遠優先於影片與未識別網頁媒體（影片不能遮擋音樂，也不能搶走暫停音樂的控制目標）；
/// 同為音樂時：即時播放中 > 同瀏覽器背景分頁保留播放中 > 上一個暫停來源 > 其他暫停來源。
fn session_pick_key(media:&NowPlaying,previous:Option<&str>,shadowed:bool)->(u8,u8,u8,u8){
    let non_music=u8::from(!media.is_music());
    let paused=u8::from(!media.playing);
    let shadowed=u8::from(shadowed);
    let not_previous=u8::from(!(paused==1 && previous.is_some_and(|p|p.eq_ignore_ascii_case(&media.source))));
    (non_music,paused,shadowed,not_previous)
}

#[cfg(test)]
mod session_pick_tests {
    use super::*;

    fn np(source:&str,playing:bool,music:bool)->NowPlaying{
        NowPlaying{source:source.into(),title:"t".into(),playing,
            playback_type:if music{MediaKind::Music}else{MediaKind::Video},..Default::default()}
    }

    fn pick<'a>(candidates:&'a [(NowPlaying,bool)],previous:Option<&str>)->&'a NowPlaying{
        &candidates.iter().min_by_key(|(m,shadowed)|session_pick_key(m,previous,*shadowed)).unwrap().0
    }

    #[test]
    fn paused_previous_source_stays_selected_over_other_paused_players(){
        let c=[(np("QQMusic.exe",false,true),false),(np("Spotify.exe",false,true),false),(np("chrome.exe",false,false),false)];
        assert_eq!(pick(&c,Some("Spotify.exe")).source,"Spotify.exe");
        assert_eq!(pick(&c,Some("chrome.exe")).source,"QQMusic.exe","音樂永遠優先於暫停中的影片");
        let videos=[(np("chrome.exe",false,false),false),(np("msedge.exe",false,false),false)];
        assert_eq!(pick(&videos,Some("msedge.exe")).source,"msedge.exe","只有非音樂會話時保留上一個暫停來源");
    }

    #[test]
    fn any_playing_source_still_takes_over_from_a_paused_previous_one(){
        let c=[(np("Spotify.exe",false,true),false),(np("QQMusic.exe",true,true),false)];
        assert_eq!(pick(&c,Some("Spotify.exe")).source,"QQMusic.exe","別的音樂播放器開始播放時照常切換");
        let v=[(np("Spotify.exe",false,true),false),(np("chrome.exe",true,false),false)];
        assert_eq!(pick(&v,Some("Spotify.exe")).source,"Spotify.exe","正在播放的影片不能搶走暫停中的音樂");
    }

    #[test]
    fn without_a_previous_source_music_still_ranks_before_video(){
        let c=[(np("chrome.exe",false,false),false),(np("ytm-rs.exe",false,true),false)];
        assert_eq!(pick(&c,None).source,"ytm-rs.exe");
    }

    #[test]
    fn shadowed_playing_music_beats_paused_music_but_yields_to_live_playing_music(){
        let pwa_paused=np("Chrome._crx_cinhimbnkkghhklpknlkffjgod",false,true);
        let mut chrome_shadowed=np("Chrome",true,true);
        chrome_shadowed.album="YouTube Music".into();
        let c=[(pwa_paused.clone(),false),(chrome_shadowed.clone(),true)];
        assert_eq!(pick(&c,Some("Chrome._crx_cinhimbnkkghhklpknlkffjgod")).source,"Chrome","背景分頁仍在播放的音樂優先於暫停中的播放器");

        let spotify_playing=np("Spotify.exe",true,true);
        let c=[(chrome_shadowed,true),(spotify_playing,false)];
        assert_eq!(pick(&c,Some("Chrome")).source,"Spotify.exe","其他即時播放的音樂優先於被覆蓋的瀏覽器分頁");
    }
}

#[cfg(test)]
mod chromium_shadow_tests {
    use super::*;

    fn ytm_playing(title:&str)->NowPlaying {
        NowPlaying{source:"Chrome".into(),title:title.into(),artist:"周杰倫".into(),album:"YouTube Music".into(),
            playing:true,position:30.0,duration:200.0,playback_type:MediaKind::Music,
            artwork:Some(Arc::new(eframe::egui::ColorImage::new([1,1],eframe::egui::Color32::RED))),..Default::default()}
    }

    fn hijacking_video(source:&str)->NowPlaying {
        NowPlaying{source:source.into(),title:"Some Video".into(),artist:"Creator".into(),album:"YouTube".into(),
            playing:true,playback_type:MediaKind::Video,..Default::default()}
    }

    #[test]
    fn chromium_shadow_keeps_playing_ytmusic_when_another_tab_hijacks_smtc(){
        let start=std::time::Instant::now();
        let mut shadows=ChromiumShadows::default();
        let mut song=ytm_playing("告白氣球");
        song.sampled_at=Some(start);
        shadows.remember_live(&song,"告白氣球",start);

        let mut waits=Vec::new();
        let (kept,shadowed)=shadows.resolve(hijacking_video("Chrome"),start+Duration::from_millis(250),|_,_,wait|{
            waits.push(wait);
            TabPresence::Active
        });
        assert!(shadowed);
        assert_eq!(kept.title,"告白氣球");
        assert_eq!(kept.source,"Chrome");
        assert!(kept.artwork.is_some(),"保留被蓋住歌曲的封面");
        assert_eq!(kept.sampled_at,Some(start));
        assert_eq!(waits,vec![true],"首次被覆蓋時短暫等待掃描");

        let (_,shadowed)=shadows.resolve(hijacking_video("Chrome"),start+Duration::from_millis(500),|_,_,wait|{
            waits.push(wait);
            TabPresence::Pending
        });
        assert!(shadowed,"Pending 在寬限期內應保留");
        assert_eq!(waits,vec![true,false],"後續輪詢改為非同步刷新");

        let (dropped,shadowed)=shadows.resolve(hijacking_video("Chrome"),start+Duration::from_millis(250)+SHADOW_PENDING_GRACE+Duration::from_millis(10),|_,_,_|TabPresence::Pending);
        assert!(!shadowed,"Pending 超過寬限期後應失效");
        assert_eq!(dropped.title,"Some Video");
    }

    #[test]
    fn chromium_shadow_clears_when_tab_pauses_ends_or_browser_closes(){
        let start=std::time::Instant::now();
        let mut shadows=ChromiumShadows::default();
        let mut song=ytm_playing("告白氣球");
        song.sampled_at=Some(start);

        shadows.remember_live(&song,"告白氣球",start);
        let (_,shadowed)=shadows.resolve(hijacking_video("msedge"),start+Duration::from_millis(250),|_,_,_|TabPresence::Active);
        assert!(!shadowed,"Chrome 的陰影不能串到 MSEdge");

        let (dropped,shadowed)=shadows.resolve(hijacking_video("Chrome"),start+Duration::from_millis(250),|_,_,_|TabPresence::Absent);
        assert!(!shadowed,"分頁暫停或關閉後應立即清除");
        assert_eq!(dropped.title,"Some Video");

        shadows.remember_live(&song,"告白氣球",start);
        let (_,shadowed)=shadows.resolve(hijacking_video("Chrome"),start+Duration::from_secs(206),|_,_,_|TabPresence::Active);
        assert!(!shadowed,"超過歌曲時長加寬限後應清除");

        shadows.remember_live(&song,"告白氣球",start);
        let paused=NowPlaying{playing:false,..song.clone()};
        shadows.remember_live(&paused,"告白氣球",start+Duration::from_secs(1));
        let (_,shadowed)=shadows.resolve(hijacking_video("Chrome"),start+Duration::from_secs(2),|_,_,_|TabPresence::Active);
        assert!(!shadowed,"使用者在瀏覽器裡明確暫停後不得復活");

        shadows.remember_live(&song,"告白氣球",start);
        shadows.prune_missing(&["msedge.exe"]);
        let (_,shadowed)=shadows.resolve(hijacking_video("Chrome"),start+Duration::from_secs(1),|_,_,_|TabPresence::Active);
        assert!(!shadowed,"瀏覽器會話消失後應清除");
    }

    #[test]
    fn chromium_shadow_matches_raw_title_when_cleaned_title_differs(){
        let start=std::time::Instant::now();
        let mut shadows=ChromiumShadows::default();
        let song=ytm_playing("晴天");
        shadows.remember_live(&song,"晴天 (Official MV)",start);
        let mut seen=String::new();
        let (_,shadowed)=shadows.resolve(hijacking_video("Chrome"),start+Duration::from_millis(100),|_,title,_|{
            seen=title.to_string();
            TabPresence::Active
        });
        assert!(shadowed);
        assert_eq!(seen,"晴天 (Official MV)");
    }
}

fn choose_media_for_source(system:Option<NowPlaying>,native:Option<NowPlaying>,previous:&str,native_pending:bool)->Option<NowPlaying>{
    // 暫停或載入下一首時保留控制物件，其他客戶端開始播放則照常切換。
    if previous.eq_ignore_ascii_case("cloudmusic.exe") && !system.as_ref().is_some_and(|m|m.playing && m.is_music())
        && (native.is_some() || native_pending) {
        if native.is_some() && system.as_ref().is_some_and(|m|m.source.eq_ignore_ascii_case(previous)){return choose_media(system,native);}
        return native;
    }
    choose_media(system,native)
}

#[cfg(windows)]
type EventToken=windows::Foundation::EventRegistrationToken;
#[cfg(windows)]
type EventRegistration<'a>=(&'a dyn Fn()->windows::core::Result<EventToken>,&'a dyn Fn(EventToken)->windows::core::Result<()>);

/// 同组事件全部成功才保留；中途失败时注销已登记的回调。
#[cfg(windows)]
fn register_media_events<const N:usize>(events:[EventRegistration<'_>;N])->windows::core::Result<[EventToken;N]>{
    let mut tokens=[EventToken::default();N];
    for (index,(register,_)) in events.iter().enumerate() {
        match register() {
            Ok(token)=>tokens[index]=token,
            Err(error)=>{
                for ((_,remove),token) in events.iter().zip(&tokens[..index]) {let _=remove(*token);}
                return Err(error);
            }
        }
    }
    Ok(tokens)
}

/// 系统媒体会话切歌、暂停或跳转时提前唤醒采样线程。
#[cfg(windows)]
struct MediaEvents {
    wake:std::thread::Thread,
    manager:Option<(windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager,[EventToken;2])>,
    sessions:Vec<(windows::Media::Control::GlobalSystemMediaTransportControlsSession,[EventToken;3])>,
    manager_failed:bool,
    sessions_complete:bool,
}
#[cfg(windows)]
impl MediaEvents {
    fn new()->Self {Self{wake:std::thread::current(),manager:None,sessions:Vec::new(),manager_failed:false,sessions_complete:false}}
    /// 事件已正常登记，可以放慢定时检查。
    fn active(&self)->bool {self.manager.is_some() && self.sessions_complete}
    fn sync(&mut self,manager:&windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager,sessions:&[windows::Media::Control::GlobalSystemMediaTransportControlsSession]) {
        use windows::Foundation::TypedEventHandler;
        if self.manager_failed {return;}
        if self.manager.as_ref().is_some_and(|(m,_)|m!=manager) {self.release();}
        if self.manager.is_none() {
            let (a,b)=(self.wake.clone(),self.wake.clone());
            let a=TypedEventHandler::new(move|_,_|{a.unpark();Ok(())});
            let b=TypedEventHandler::new(move|_,_|{b.unpark();Ok(())});
            let tokens=register_media_events([
                (&||manager.SessionsChanged(&a),&|token|manager.RemoveSessionsChanged(token)),
                (&||manager.CurrentSessionChanged(&b),&|token|manager.RemoveCurrentSessionChanged(token)),
            ]);
            match tokens {Ok(tokens)=>self.manager=Some((manager.clone(),tokens)),Err(_)=>{self.manager_failed=true;return;}}
        }
        // 已退出的会话注销事件；新出现的会话登记。
        self.sessions.retain(|(session,tokens)|{
            let keep=sessions.contains(session);
            if !keep {let _=session.RemoveMediaPropertiesChanged(tokens[0]);let _=session.RemovePlaybackInfoChanged(tokens[1]);let _=session.RemoveTimelinePropertiesChanged(tokens[2]);}
            keep
        });
        for session in sessions {
            if self.sessions.iter().any(|(known,_)|known==session) {continue;}
            let (a,b,c)=(self.wake.clone(),self.wake.clone(),self.wake.clone());
            let a=TypedEventHandler::new(move|_,_|{a.unpark();Ok(())});
            let b=TypedEventHandler::new(move|_,_|{b.unpark();Ok(())});
            let c=TypedEventHandler::new(move|_,_|{c.unpark();Ok(())});
            let tokens=register_media_events([
                (&||session.MediaPropertiesChanged(&a),&|token|session.RemoveMediaPropertiesChanged(token)),
                (&||session.PlaybackInfoChanged(&b),&|token|session.RemovePlaybackInfoChanged(token)),
                (&||session.TimelinePropertiesChanged(&c),&|token|session.RemoveTimelinePropertiesChanged(token)),
            ]);
            if let Ok(tokens)=tokens {self.sessions.push((session.clone(),tokens));}
        }
        // 会话登记不完整时沿用原定时间隔，并在下一轮补登记。
        self.sessions_complete=self.sessions.len()==sessions.len();
    }
    fn release(&mut self) {
        for (session,tokens) in self.sessions.drain(..) {
            let _=session.RemoveMediaPropertiesChanged(tokens[0]);let _=session.RemovePlaybackInfoChanged(tokens[1]);let _=session.RemoveTimelinePropertiesChanged(tokens[2]);
        }
        if let Some((manager,tokens))=self.manager.take() {let _=manager.RemoveSessionsChanged(tokens[0]);let _=manager.RemoveCurrentSessionChanged(tokens[1]);}
        self.sessions_complete=false;
    }
}
#[cfg(windows)]
impl Drop for MediaEvents {fn drop(&mut self){self.release();}}

/// 系统事件可用时的定时检查间隔：系统会话的变化由事件即时唤醒，只需低频兜底；
/// 进度靠读播放器内存的来源（酷狗、网易云、波点、酷我）没有事件，仍按原间隔读取。
fn event_interval(requested:u32,idle:bool,source:&str)->u32 {
    if idle {return idle_interval(requested).max(3000);}
    let memory=matches!(source.to_ascii_lowercase().as_str(),"kugou"|"kugou.exe"|"cloudmusic.exe"|"bodian_pc.exe"|"kwmusic.exe");
    if memory {requested}else{requested.max(1000)}
}

#[cfg(windows)]
fn query(artwork:&mut ArtworkCache) -> Option<NowPlaying> {
    let result=query_system(artwork);artwork.system_result(result,std::time::Instant::now())
}

#[cfg(windows)]
fn query_system(artwork:&mut ArtworkCache) -> Result<Option<NowPlaying>,()> {
    use windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager;

    if artwork.manager.is_none(){artwork.manager=media_result(GlobalSystemMediaTransportControlsSessionManager::RequestAsync);}
    let mgr=artwork.manager.clone().ok_or(())?;
    let current=mgr.GetCurrentSession().ok();
    let mut sessions=current.iter().cloned().collect::<Vec<_>>();
    let all=mgr.GetSessions().map_err(|_|{artwork.manager=None;artwork.events=None;})?;
    for session in all{if !sessions.contains(&session){sessions.push(session);}}
    artwork.events.get_or_insert_with(MediaEvents::new).sync(&mgr,&sessions);
    if sessions.is_empty(){
        artwork.chromium_shadows.prune_missing(&[]);
        return Ok(None);
    }
    let now=std::time::Instant::now();
    let present_browsers:Vec<&'static str>=sessions.iter()
        .filter_map(|session|session.SourceAppUserModelId().ok().and_then(|id|chromium_browser_key(&id.to_string())))
        .collect();
    artwork.chromium_shadows.prune_missing(&present_browsers);
    // 先比較全部會話；影片不能遮擋音樂，封面只為最終選中的會話讀取。
    let previous=artwork.system.as_ref().map(|(media,_)|media.source.clone());
    let mut unreadable_previous=false;
    let (session,mut media,raw_title,shadowed)=sessions.iter().filter_map(|session|{
        let read=read_session(session,artwork);
        if read.is_none() && session.SourceAppUserModelId().ok().is_some_and(|id|previous.as_deref()==Some(id.to_string().as_str())){unreadable_previous=true;}
        read.map(|(media,raw_title)|{
            let (media,shadowed)=artwork.chromium_shadows.resolve(media,now,browser_tab::ytmusic_tab_presence);
            (session,media,raw_title,shadowed)
        })
    })
        .min_by_key(|(_,media,_,shadowed)|session_pick_key(media,previous.as_deref(),*shadowed)).ok_or(())?;
    music_log::player(&media.source);
    // 當前播放器正在過載時，不把暫停中的另一客戶端當成使用者切換了播放源。
    if media_rank(&media)>0 && unreadable_previous{return Err(());}
    if !shadowed {
        let key=format!("{}|{}|{}|{}",media.source,media.title,media.artist,media.album);
        let session=session.clone();
        let expected_title=raw_title.clone();
        media.artwork=artwork.poll(key,move ||{
            let props=artwork_result(||session.TryGetMediaPropertiesAsync())?;
            if media_text(props.Title())?!=expected_title{return None;}read_artwork(&props)
        });
        artwork.chromium_shadows.remember_live(&media,&raw_title,now);
    }
    Ok(Some(media))
}

#[cfg(windows)]
fn media_text(value:windows::core::Result<windows::core::HSTRING>)->Option<String>{
    let value=value.unwrap_or_default();
    if value.len()>4096{crate::resources::REJECTED_DATA.fetch_add(1,std::sync::atomic::Ordering::Relaxed);return None;}
    Some(value.to_string())
}

#[cfg(windows)]
fn read_session(session:&windows::Media::Control::GlobalSystemMediaTransportControlsSession,_artwork:&mut ArtworkCache)->Option<(NowPlaying,String)>{
    let props=media_result(||session.TryGetMediaPropertiesAsync())?;
    let raw_title = media_text(props.Title())?;
    let title = crate::lyrics::clean_ytmusic_title(&raw_title);
    let mut artist = crate::lyrics::clean_ytmusic_artist(&media_text(props.Artist()).unwrap_or_default());
    if title.is_empty() {
        return None;
    }
    let mut playing = false;
    let mut position = 0.0;
    let mut duration = 0.0;
    let mut sampled_at=None;
    let mut event_time_ms=None;
    let mut playback_type=props.PlaybackType().ok().and_then(|kind|kind.Value().ok());
    if let Ok(info) = session.GetPlaybackInfo() {
        let info_type=info.PlaybackType().ok().and_then(|kind|kind.Value().ok());
        if playback_type.is_none() || info_type.is_some_and(|kind|kind.0==2){playback_type=info_type;}
        if let Ok(status) = info.PlaybackStatus() {
            playing = status == windows::Media::Control::GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
        }
    }
    if let Ok(tl) = session.GetTimelineProperties() {
        event_time_ms=tl.LastUpdatedTime().ok().and_then(|at|at.UniversalTime.checked_sub(116444736000000000))
            .filter(|at|*at>0).map(|at|at as u64/10000);
        sampled_at=Some(std::time::Instant::now());
        if let Ok(p) = tl.Position() {
            position = p.Duration as f64 / 10_000_000.0;
        }
        // SMTC 只在事件發生時更新 Position；播放中要按 LastUpdatedTime 外推到「現在」。
        if playing {
            if let Ok(at) = tl.LastUpdatedTime() {
                let now = unsafe { windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime() };
                let now = ((now.dwHighDateTime as i64) << 32) | now.dwLowDateTime as i64;
                let lag = (now - at.UniversalTime) as f64 / 10_000_000.0;
                if (0.0..86_400.0).contains(&lag) {
                    position += lag;
                }
            }
        }
        if let Ok(e) = tl.EndTime() {
            duration = e.Duration as f64 / 10_000_000.0;
        }
    }
    let source=media_text(session.SourceAppUserModelId())?;
    let has_position=position>0.0 || duration>0.0 || event_time_ms.is_some();
    let mut album=media_text(props.AlbumTitle())?;
    if apple_music::is_source(&source){
        (artist,album)=apple_music::metadata(artist,album);
    }
    if !has_position{sampled_at=None;}
    let playback_type=match playback_type.map(|kind|kind.0){Some(1)=>MediaKind::Music,Some(2)=>MediaKind::Video,_=>MediaKind::Unknown};
    // 網頁版 YouTube Music 的專輯常是空的，會話裡也沒有網址，kind() 會把它當成一般網頁媒體而隱藏。
    // 這裡看瀏覽器分頁確認，確認後補上專輯名，讓 kind() 走「專輯含 YouTube Music」那條既有規則。
    // 掃描在背景進行，第一次輪詢可能還沒有結果，下一次就有。
    if album.trim().is_empty() && playback_type!=MediaKind::Video && is_chromium_tab_source(&source) && browser_tab::is_ytmusic_page(&source,&raw_title,&artist) {
        album="YouTube Music".into();
    }
    Some((NowPlaying { title, artist, album, source, song_id:None, playing, position, sampled_at, event_time_ms, duration, artwork:None, playback_type, volume:None }, raw_title))
}

#[cfg(not(windows))]
fn query(_artwork:&mut ArtworkCache) -> Option<NowPlaying> {
    None
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Transport {
    Toggle,
    Next,
    Prev,
    /// 跳到第幾秒。
    Seek(f64),
    SetVolume(u32),
    SetMute(bool),
}

type ControlRequest=(Transport,String,std::time::Instant,Option<std::sync::mpsc::SyncSender<bool>>);
pub struct ControlWorker {requests:std::sync::mpsc::SyncSender<ControlRequest>}
impl ControlWorker {
    pub fn start(ctx:eframe::egui::Context)->Option<Self>{
        Self::start_with(ctx,|command,source|match command{
            Transport::Seek(seconds)=>seek(seconds,source),
            Transport::SetVolume(percent)=>crate::music_volume::set_volume(source,percent),
            Transport::SetMute(muted)=>crate::music_volume::set_mute(source,muted),
            _=>{control(command,source);true}
        })
    }
    fn start_with(ctx:eframe::egui::Context,handle:impl Fn(Transport,&str)->bool+Send+'static)->Option<Self>{
        let (requests,rx)=std::sync::mpsc::sync_channel::<ControlRequest>(8);
        crate::resources::CONTROL.spawn(move||{
            let _apartment=init_winrt();
            while let Ok(first)=rx.recv(){
                // 拖動進度條會連續排入多次跳轉；QQ 音樂的跳轉要遍歷播放器介面並等待回讀，只執行同一播放器的最後一次。
                let mut batch=vec![first];
                while let Ok(next)=rx.try_recv(){batch.push(next);}
                let mut batch=batch.into_iter().peekable();
                while let Some((command,source,created,result))=batch.next(){
                    let superseded=batch.peek().is_some_and(|next|next.1==source && matches!((command,next.0),
                        (Transport::Seek(_),Transport::Seek(_)) | (Transport::SetVolume(_),Transport::SetVolume(_))));
                    let success=if superseded {false}
                        else if created.elapsed()>Duration::from_secs(5){crate::resources::CONTROL_DROPPED.fetch_add(1,std::sync::atomic::Ordering::Relaxed);false}
                        else{handle(command,&source)};
                    if let Some(tx)=result{let _=tx.try_send(success);ctx.request_repaint();}
                }
            }
        })?;
        Some(Self{requests})
    }
    pub fn submit(&self,command:Transport,source:String)->Result<Option<std::sync::mpsc::Receiver<bool>>,()>{
        let (result,receiver)=if matches!(command,Transport::Seek(_)|Transport::SetVolume(_)|Transport::SetMute(_)){let (tx,rx)=std::sync::mpsc::sync_channel(1);(Some(tx),Some(rx))}else{(None,None)};
        self.requests.try_send((command,source,std::time::Instant::now(),result)).map_err(|_|{crate::resources::CONTROL_DROPPED.fetch_add(1,std::sync::atomic::Ordering::Relaxed);})?;
        Ok(receiver)
    }
}

/// 控制當前媒體會話（播放/暫停、上一首、下一首）。
#[cfg(windows)]
pub fn control(cmd: Transport,source:&str) {
    if let Transport::SetVolume(percent)=cmd {crate::music_volume::set_volume(source,percent);return;}
    if let Transport::SetMute(muted)=cmd {crate::music_volume::set_mute(source,muted);return;}
    if let Transport::Seek(seconds)=cmd {let _=seek(seconds,source);return;}
    if source.eq_ignore_ascii_case("bodian_pc.exe"){let _=bodian::control(cmd);return;}
    if source.eq_ignore_ascii_case("kwmusic.exe"){let _=kuwo::control(cmd);return;}
    use windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager;
    let _apartment=init_winrt();
    let session=media_result(GlobalSystemMediaTransportControlsSessionManager::RequestAsync)
        .and_then(|mgr|mgr.GetSessions().ok()).and_then(|sessions|sessions.into_iter().find(|session|session.SourceAppUserModelId().ok().is_some_and(|id|id.to_string()==source)));
    let Some(session)=session else{
        if source.eq_ignore_ascii_case("cloudmusic.exe"){netease_playback::control(cmd);}
        return;
    };
    let _=media_result(||match cmd {
        Transport::Toggle => session.TryTogglePlayPauseAsync(),
        Transport::Next => session.TrySkipNextAsync(),
        Transport::Prev => session.TrySkipPreviousAsync(),
        Transport::Seek(secs) => session.TryChangePlaybackPositionAsync((secs.max(0.0) * 10_000_000.0) as i64),
        Transport::SetVolume(_)|Transport::SetMute(_)=>unreachable!(),
    });
}

#[cfg(not(windows))]
pub fn control(_cmd: Transport,_source:&str) {}

/// QQ 音樂自帶的 `/seekto <秒>` 命令：由客戶端的單例項通道轉交給正在執行的 QQ 音樂，不依賴視窗和介面結構，
/// 最小化時同樣有效。22.82 起介面改由 QBCore 渲染、點選進度條的回退失效，系統跳轉也只回報成功不實際跳轉，
/// 這是新版唯一可用的跳轉方式（本機 22.82 實測）。只在 QQ 音樂已執行時呼叫其自身程式，不會啟動新的客戶端。
/// 方案來自 cayww 的 PR #162。
#[cfg(windows)]
fn qq_seek_command(seconds:f64)->bool{
    let Some(path)=player_process::pids_named("QQMusic.exe").into_iter().find_map(player_process::image_path) else{return false;};
    let directory=std::path::Path::new(&path).parent().map(std::path::Path::to_path_buf);
    let mut command=std::process::Command::new(&path);
    if let Some(directory)=directory {command.current_dir(directory);}
    command.arg("/seekto").arg((seconds.max(0.0).round() as u64).to_string())
        .stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null())
        .spawn().is_ok()
}

/// 跳轉在工作執行緒執行；專用回退必須回讀實際位置，避免播放器介面假成功。
#[cfg(windows)]
pub fn seek(seconds:f64,source:&str)->bool {
    if !seconds.is_finite() || seconds<0.0{return false;}
    static LOCK:Mutex<()>=Mutex::new(());
    let Ok(_lock)=LOCK.lock()else{return false;};
    if source.eq_ignore_ascii_case("kwmusic.exe"){return kuwo::seek(seconds);}
    if matches!(source.to_ascii_lowercase().as_str(),"kugou"|"kugou.exe") {
        let native=kugou_control::seek(seconds);
        music_log::state("酷狗跳轉",if native{"本機介面可用"}else{"本機介面不可用，改用系統跳轉"});
        music_compat::set("KuGou.exe",music_compat::Item::Seek,if native{music_compat::Support::Ok}else{music_compat::Support::Unavailable("本機跳轉介面不可用（較舊版本），改用系統跳轉".into())});
        if native{return true;}
    }
    let _apartment=init_winrt();
    use windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager as Manager;
    let session=media_result(Manager::RequestAsync).and_then(|mgr|mgr.GetSessions().ok())
        .and_then(|sessions|sessions.into_iter().find(|s|s.SourceAppUserModelId().ok().is_some_and(|id|id.to_string().eq_ignore_ascii_case(source))));
    if apple_music::is_source(source){return session.as_ref().is_some_and(|session|seek_apple(session,source,seconds));}
    let native=is_qqmusic(source);
    let timeline=||->Option<(f64,f64)>{
        let tl=session.as_ref()?.GetTimelineProperties().ok()?;
        Some((tl.Position().ok()?.Duration as f64/10_000_000.0,tl.EndTime().ok()?.Duration as f64/10_000_000.0))
    };
    let duration=timeline().map(|(_,duration)|duration).unwrap_or(0.0);
    let target=if duration>0.0{seconds.min(duration)}else{seconds};
    let enabled=session.as_ref().and_then(|s|s.GetPlaybackInfo().ok()).and_then(|i|i.Controls().ok())
        .and_then(|c|c.IsPlaybackPositionEnabled().ok()).unwrap_or(false);
    let paused_qq=native && session.as_ref().and_then(|s|s.GetPlaybackInfo().ok())
        .and_then(|info|info.PlaybackStatus().ok()).is_some_and(|status|status!=windows::Media::Control::GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing);
    let accepted=(!native || enabled) && session.as_ref().and_then(|s|media_result(||s.TryChangePlaybackPositionAsync((target*10_000_000.0)as i64)))==Some(true);
    if !native{return accepted;}
    // 依次嘗試：系統介面 → QQ 音樂自帶的 /seekto 命令 → 點選介面進度條（舊版）。每一級都回讀位置確認。
    for stage in 0..3 {
        match stage {
            0=>{if !accepted{continue;}}
            1=>{if !qq_seek_command(target){continue;}}
            _=>{if !player_seek::seek(source,target,duration){return false;}}
        }
        let start=std::time::Instant::now();
        let timeout=match stage {0=>Duration::from_millis(600),1=>Duration::from_secs(3),_=>Duration::from_secs(2)};
        let mut pause_requested=false;
        while start.elapsed()<timeout {
            std::thread::sleep(Duration::from_millis(100));
            if timeline().is_some_and(|(current,total)|(total-duration).abs()<1.5 && seek_arrived(current,target,start.elapsed().as_secs_f64())){
                // QQ 的原生進度條會自動續播；確認續播事件後再恢復暫停，避免命令被覆蓋。
                if paused_qq && session.as_ref().and_then(|s|s.GetPlaybackInfo().ok()).and_then(|i|i.PlaybackStatus().ok())
                    ==Some(windows::Media::Control::GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing){
                    if !pause_requested {
                        if session.as_ref().and_then(|s|media_result(||s.TryTogglePlayPauseAsync()))!=Some(true){return false;}
                        pause_requested=true;
                    }
                    continue;
                }
                return true;
            }
        }
    }
    false
}

#[cfg(windows)]
fn seek_apple(session:&windows::Media::Control::GlobalSystemMediaTransportControlsSession,source:&str,seconds:f64)->bool{
    use windows::Media::Control::GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status;
    let status=||session.GetPlaybackInfo().ok()?.PlaybackStatus().ok();
    let Some(before)=status()else{return false;};let paused=before!=Status::Playing;
    let Some(duration)=session.GetTimelineProperties().ok().and_then(|tl|tl.EndTime().ok()).map(|time|time.Duration as f64/10_000_000.0)else{return false;};
    if duration<=0.0{return false;}let target=seconds.min(duration);
    let wait=|timeout:Duration,ready:&dyn Fn()->bool|{
        let start=std::time::Instant::now();
        loop{if ready(){return true;}if start.elapsed()>=timeout{return false;}std::thread::sleep(Duration::from_millis(100));}
    };
    let success=(||{
        // Apple Music 暫停時忽略滑塊設定；跳轉完成後恢復原來的暫停狀態。
        if paused && (media_result(||session.TryPlayAsync())!=Some(true) || !wait(Duration::from_secs(2),&||status()==Some(Status::Playing))){return false;}
        for attempt in 0..2 {
            if !player_seek::seek(source,target,duration){return false;}
            let start=std::time::Instant::now();
            let timeout=if attempt==0{Duration::from_millis(500)}else{Duration::from_secs(2)};
            if wait(timeout,&||session.GetTimelineProperties().ok().is_some_and(|tl|{
                tl.EndTime().ok().is_some_and(|total|(total.Duration as f64/10_000_000.0-duration).abs()<1.5)
                    && tl.Position().ok().is_some_and(|position|seek_arrived(position.Duration as f64/10_000_000.0,target,start.elapsed().as_secs_f64()))
            })){return true;}
        }
        false
    })();
    if paused {
        let mut accepted=media_result(||session.TryPauseAsync())==Some(true);
        let start=std::time::Instant::now();let mut paused_at=None;let mut seen_pause=false;let mut retried=false;
        // 原生滑塊可能稍後再次續播，連續確認暫停後才結束；只補發一次暫停。
        while start.elapsed()<Duration::from_secs(3){
            let current=status();
            if current==Some(Status::Paused){
                seen_pause=true;let since=paused_at.get_or_insert_with(std::time::Instant::now);
                if since.elapsed()>=Duration::from_millis(500){return success && accepted;}
            }else{
                paused_at=None;
                if current==Some(Status::Playing) && seen_pause && !retried{accepted&=media_result(||session.TryPauseAsync())==Some(true);retried=true;}
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        return false;
    }
    success
}

#[cfg(not(windows))]
pub fn seek(_seconds:f64,_source:&str)->bool {false}

fn seek_arrived(current:f64,target:f64,elapsed:f64)->bool {
    current.is_finite() && target.is_finite() && current>=target-3.0 && current<=target+elapsed+3.0
}

#[test]
fn seek_confirmation_rejects_unchanged_position_and_accepts_playback_advance(){
    assert!(!seek_arrived(14.0,27.0,2.0));
    assert!(!seek_arrived(180.0,60.0,2.0));
    assert!(seek_arrived(60.0,60.0,0.2));
    assert!(seek_arrived(62.0,60.0,2.0));
    assert!(!seek_arrived(f64::NAN,60.0,2.0));
}

#[cfg(windows)]
struct MediaApartment(Option<windows::Win32::System::Com::CO_MTA_USAGE_COOKIE>);
#[cfg(windows)]
impl Drop for MediaApartment {fn drop(&mut self){if let Some(cookie)=self.0 {let _=unsafe{windows::Win32::System::Com::CoDecrementMTAUsage(cookie)};}}}
#[cfg(windows)]
fn init_winrt()->MediaApartment {MediaApartment(unsafe{windows::Win32::System::Com::CoIncrementMTAUsage().ok()})}

#[cfg(windows)]
pub(crate) fn diagnostic_sessions() -> Option<Vec<serde_json::Value>> {
    use windows::Media::{
        Control::{GlobalSystemMediaTransportControlsSessionManager as Manager,
            GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status},
        MediaPlaybackType as Kind,
    };
    let _apartment = init_winrt();
    let manager = media_result(Manager::RequestAsync)?;
    let sessions = manager.GetSessions().ok()?;
    Some(sessions.into_iter().map(|session| {
        let source = session.SourceAppUserModelId().ok().map(|id| id.to_string());
        let playback = session.GetPlaybackInfo().ok();
        let status = playback.as_ref().and_then(|info| info.PlaybackStatus().ok())
            .map(|status| match status {
                Status::Closed => "Closed",
                Status::Opened => "Opened",
                Status::Changing => "Changing",
                Status::Stopped => "Stopped",
                Status::Playing => "Playing",
                Status::Paused => "Paused",
                _ => "Unknown",
            });
        let kind = playback.and_then(|info| info.PlaybackType().ok())
            .and_then(|kind| kind.Value().ok()).map(|kind| match kind {
                Kind::Music => "Music",
                Kind::Video => "Video",
                Kind::Image => "Image",
                _ => "Unknown",
            });
        let duration = session.GetTimelineProperties().ok()
            .and_then(|timeline| timeline.EndTime().ok()).is_some_and(|end| end.Duration > 0);
        let properties = media_result(|| session.TryGetMediaPropertiesAsync());
        serde_json::json!({
            "Source": source, "Status": status, "Type": kind, "HasDuration": duration,
            "HasTitle": properties.as_ref().and_then(|p| p.Title().ok()).is_some_and(|s| !s.is_empty()),
            "HasArtist": properties.as_ref().and_then(|p| p.Artist().ok()).is_some_and(|s| !s.is_empty()),
            "HasAlbum": properties.as_ref().and_then(|p| p.AlbumTitle().ok()).is_some_and(|s| !s.is_empty()),
            "HasThumbnail": properties.is_some_and(|p| p.Thumbnail().is_ok()),
        })
    }).collect())
}

#[cfg(not(windows))]
fn init_winrt() {}

// 音樂客戶端可能重複上報同一播放位置，保留該位置首次取樣的時間。
#[derive(Default)]
struct PlaybackClock { previous: Option<NowPlaying> }
impl PlaybackClock {
    fn update(&mut self, media: &mut NowPlaying) {
        if !media.is_music() || media.sampled_at.is_none() {
            self.previous=None;
            return;
        }
        if let Some(previous)=&self.previous {
            if media.playing && previous.playing && media.source==previous.source
                && media.title==previous.title && media.artist==previous.artist && media.album==previous.album
                && media.song_id==previous.song_id
                && media.position==previous.position && previous.sampled_at.is_some() {
                media.sampled_at=previous.sampled_at;
            }
        }
        self.previous=Some(media.clone());
    }
}

#[test]
fn kugou_repeated_samples_do_not_freeze_lyrics() {
    let mut clock=PlaybackClock::default();
    let start=std::time::Instant::now();
    let mut media=NowPlaying{source:"KuGou.exe".into(),title:"歌曲".into(),artist:"歌手".into(),
        position:42.0,playing:true,sampled_at:Some(start),..Default::default()};
    clock.update(&mut media);
    let lyrics=crate::lyrics::parse_lrc("[00:42.00]第一句\n[00:45.00]第二句");
    for second in 1..=8 {
        let now=start+Duration::from_secs(second);
        media.sampled_at=Some(now);
        clock.update(&mut media);
        let position=media.position+now.duration_since(media.sampled_at.unwrap()).as_secs_f64();
        assert_eq!(position,42.0+second as f64,"重复采样不能把进度拉回原地");
        if second>=3 {assert_eq!(lyrics.index_at(position as f32),Some(1));}
    }
    // 新位置、暫停、恢復、切歌和切換播放器必須建立新的取樣基準。
    for (position,playing,title,source) in [(12.0,true,"歌曲","KuGou.exe"),(12.0,false,"歌曲","KuGou.exe"),
        (12.0,true,"歌曲","KuGou.exe"),(12.0,true,"新歌","KuGou.exe"),(12.0,true,"新歌","QQMusic.exe")] {
        let now=media.sampled_at.unwrap()+Duration::from_secs(1);
        media.position=position;media.playing=playing;media.title=title.into();media.source=source.into();media.sampled_at=Some(now);
        clock.update(&mut media);
        assert_eq!(media.sampled_at,Some(now));
        assert_eq!(media.position,position);
    }
}

#[test]
fn other_clients_repeated_samples_keep_the_clock_running() {
    for source in ["QQMusic.exe","SodaMusic.exe","Spotify.exe","cloudmusic.exe","msedge.exe"] {
        let mut clock=PlaybackClock::default();
        let start=std::time::Instant::now();
        let mut media=NowPlaying{source:source.into(),title:"歌曲".into(),artist:"歌手".into(),album:"专辑".into(),
            position:10.0,duration:120.0,playing:true,sampled_at:Some(start),..Default::default()};
        clock.update(&mut media);
        for second in 1..=5 {
            media.sampled_at=Some(start+Duration::from_secs(second));
            clock.update(&mut media);
            assert_eq!(media.sampled_at,Some(start),"{source} 重复位置不能重置采样时刻");
        }
        for position in [16.0,17.0,4.0,90.0] {
            let now=start+Duration::from_secs(10);
            media.position=position;media.sampled_at=Some(now);
            clock.update(&mut media);
            assert_eq!(media.sampled_at,Some(now),"{source} 必须跟随新位置");
        }
        for change in 0..7 {
            let now=start+Duration::from_secs(20+change);
            match change {
                0=>media.playing=false,
                1=>media.playing=true,
                2=>media.title="新歌".into(),
                3=>media.artist="另一歌手".into(),
                4=>media.album="另一专辑".into(),
                5=>media.song_id=Some(123),
                _=>media.source="另一个播放器".into(),
            }
            media.sampled_at=Some(now);clock.update(&mut media);
            assert_eq!(media.sampled_at,Some(now),"{source} 状态变化必须重置时钟");
        }
        // 會話消失或缺少有效時間軸後，恢復時不能沿用舊計時。
        clock.update(&mut NowPlaying::default());
        let now=start+Duration::from_secs(30);
        media.sampled_at=Some(now);clock.update(&mut media);assert_eq!(media.sampled_at,Some(now));
        media.sampled_at=None;clock.update(&mut media);assert_eq!(media.sampled_at,None);
        media.sampled_at=Some(now);clock.update(&mut media);assert_eq!(media.sampled_at,Some(now));
    }
}

#[derive(Default)]
struct MediaMemory {last:Option<(NowPlaying,std::time::Instant)>}
impl MediaMemory {
    fn update(&mut self,media:&mut NowPlaying,now:std::time::Instant){
        if media.playback_type==MediaKind::Video{self.last=None;return;}
        if media.title.trim().is_empty(){
            // 會話重建時可短暫返回空值；保留視窗不重新整理期限，真正退出最多延遲兩秒收起。
            if let Some((old,at))=&self.last {
                if now.duration_since(*at)<=Duration::from_secs(2) && (media.source.is_empty() || media.source==old.source){
                    *media=old.clone();return;
                }
            }
            self.last=None;return;
        }
        let complete=!media.artist.trim().is_empty() && media.duration>0.0;
        if let Some((old,at))=&self.last {
            // 一路來源暫時沒有 song_id（SMTC 不提供）不算換歌；兩路都有且不同才是另一首。
            let same=media.source==old.source && media.title==old.title
                && (media.song_id.is_none() || old.song_id.is_none() || media.song_id==old.song_id)
                && (media.artist.trim().is_empty() || crate::lyrics::artist_set(&media.artist)==crate::lyrics::artist_set(&old.artist));
            if same && now.duration_since(*at)<=Duration::from_secs(2) {
                if media.artist.trim().is_empty(){media.artist=old.artist.clone();}
                if media.song_id.is_none(){media.song_id=old.song_id;}
                if media.duration<=0.0{media.duration=old.duration;}
                // 同一歌曲的秒數舍入波動不代表換歌，避免重置歌詞和重複請求。
                if (media.duration-old.duration).abs()<=1.0{media.duration=old.duration;}
            }else if !same {self.last=None;}
        }
        if complete{self.last=Some((media.clone(),now));}
    }
}

pub struct Poller {
    enabled:Arc<std::sync::atomic::AtomicBool>,stop:Arc<std::sync::atomic::AtomicBool>,worker:Option<std::thread::JoinHandle<()>>,
    interval_ms:Arc<std::sync::atomic::AtomicU32>,
}
/// 看著音樂頁或剛點過播放控制時的取樣間隔，與改版前一致。
pub const POLL_FAST:Duration=Duration::from_millis(250);
/// 島上收起顯示歌詞時：換歌、暫停最多晚半秒，歌詞進度由本地時鐘推算，不受影響。
pub const POLL_LYRICS:Duration=Duration::from_millis(500);
/// 其他時候只需跟上歌名和播放狀態。
pub const POLL_BACKGROUND:Duration=Duration::from_millis(1000);
/// 沒有任何播放器在放時，按請求間隔的 4 倍再放慢，限制在 1～2 秒。
fn idle_interval(requested:u32)->u32{requested.saturating_mul(4).clamp(1000,2000)}
impl Poller {
    pub fn store(&self,enabled:bool,order:std::sync::atomic::Ordering){self.enabled.store(enabled,order);}
    /// 調整取樣間隔；變快時立即喚醒取樣執行緒補查一次，展開音樂頁或點控制按鈕後馬上看到最新狀態。
    pub fn set_interval(&self,interval:Duration){
        let ms=interval.as_millis().clamp(50,10_000) as u32;
        let previous=self.interval_ms.swap(ms,std::sync::atomic::Ordering::Relaxed);
        if ms<previous {if let Some(worker)=&self.worker{worker.thread().unpark();}}
    }
}
impl Drop for Poller {
    fn drop(&mut self){
        self.stop.store(true,std::sync::atomic::Ordering::Release);
        if let Some(worker)=&self.worker{worker.thread().unpark();}
    }
}

/// 後臺執行緒：重新整理正在播放；持有者銷燬後停止，不在介面執行緒等待 COM 返回。
pub fn spawn_poller(state: Shared,ctx:eframe::egui::Context)->Poller {
    let enabled=Arc::new(std::sync::atomic::AtomicBool::new(true));
    let active=enabled.clone();
    let stop=Arc::new(std::sync::atomic::AtomicBool::new(false));let stopped=stop.clone();
    let interval_ms=Arc::new(std::sync::atomic::AtomicU32::new(POLL_FAST.as_millis() as u32));let requested=interval_ms.clone();
    let worker=crate::resources::POLLER.spawn(move || {
        let _apartment=init_winrt();
        let mut artwork=ArtworkCache::default();
        let mut playback_clock=PlaybackClock::default();
        let mut memory=MediaMemory::default();
        let mut selected_source=String::new();
        let mut volume=crate::music_volume::Reader::default();
        #[cfg(windows)]
        let mut bodian=bodian::Reader::default();
        #[cfg(windows)]
        let mut kuwo=kuwo::Reader::default();
        #[cfg(windows)]
        let mut cover_search=cover_search::CoverSearch::default();
        #[cfg(windows)]
        let mut gaps=music_gaps::Tracker::default();
        loop {
            if stopped.load(std::sync::atomic::Ordering::Acquire) || Arc::strong_count(&state)==1{break;}
            if !active.load(std::sync::atomic::Ordering::Relaxed){
                artwork.clear(false);playback_clock=PlaybackClock::default();memory=MediaMemory::default();selected_source.clear();
                #[cfg(windows)] {bodian=bodian::Reader::default();kuwo=kuwo::Reader::default();}
                if let Ok(mut current)=state.lock(){if !current.title.is_empty(){*current=NowPlaying::default();ctx.request_repaint();}}
                std::thread::park_timeout(Duration::from_millis(250));continue;
            }
            let system=query(&mut artwork);
            #[cfg(windows)]
            let native=bodian.poll().into_iter().chain(kuwo.poll()).min_by_key(media_rank);
            #[cfg(windows)]
            let native_pending=false;
            #[cfg(not(windows))]
            let native=None;
            #[cfg(not(windows))]
            let native_pending=false;
            let mut np=choose_media_for_source(system,native,&selected_source,native_pending).unwrap_or_default();
            memory.update(&mut np,std::time::Instant::now());
            np.volume=volume.poll(&np.source);
            if !np.source.is_empty(){selected_source=np.source.clone();}
            // 播放器沒給封面（缺系統縮圖、電臺 / FM 等模式）時按歌名線上找一張。
            #[cfg(windows)]
            if np.artwork.is_none(){np.artwork=cover_search.fill(&np,std::time::Instant::now());}
            playback_clock.update(&mut np);
            #[cfg(windows)]
            if let Some(line)=gaps.observe(&np,std::time::Instant::now()){music_gaps::record(&line,&np.source);}
            let idle=np.title.is_empty();
            if idle {
                artwork.clear(true);
            }
            if let Ok(mut cur) = state.lock() {
                let changed=cur.title!=np.title || cur.artist!=np.artist || cur.playing!=np.playing
                    || cur.source!=np.source || cur.song_id!=np.song_id || cur.duration!=np.duration || cur.volume!=np.volume
                    || cur.sampled_at.is_some()!=np.sampled_at.is_some()
                    || cur.artwork.as_ref().zip(np.artwork.as_ref()).map_or(cur.artwork.is_some()!=np.artwork.is_some(),|(old,new)|!Arc::ptr_eq(old,new));
                *cur = np;
                if changed{ctx.request_repaint();}
            }
            let wait=requested.load(std::sync::atomic::Ordering::Relaxed);
            #[cfg(windows)]
            let evented=artwork.events.as_ref().is_some_and(MediaEvents::active);
            #[cfg(not(windows))]
            let evented=false;
            let wait=if evented{event_interval(wait,idle,&selected_source)}else if idle{idle_interval(wait)}else{wait};
            std::thread::park_timeout(Duration::from_millis(wait.into()));
        }
    });
    Poller{enabled,stop,worker,interval_ms}
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ytmusic_sources_are_recognised_including_browsers() {
        for source in YTMUSIC_SOURCE_IDS.iter().copied().chain(["YouTube Music Desktop App","Pear Desktop","MSEDGE.EXE"]) {
            assert!(is_ytmusic_source(source),"{source}");
        }
        for source in ["Spotify.exe","cloudmusic.exe","QQMusic.exe","firefox.exe"] {assert!(!is_ytmusic_source(source),"{source}");}
    }

    #[test]
    fn browser_topic_channel_is_music_but_plain_browser_media_is_not() {
        let topic=NowPlaying{source:"chrome.exe".into(),title:"Song".into(),artist:"Artist - Topic".into(),playback_type:MediaKind::Music,..Default::default()};
        assert_eq!(topic.kind(),MediaKind::Music);
        let plain=NowPlaying{source:"chrome.exe".into(),title:"Clip".into(),artist:"Creator".into(),playback_type:MediaKind::Music,..Default::default()};
        assert_eq!(plain.kind(),MediaKind::Unknown,"没有专辑信息的浏览器媒体不自动认作歌曲");
    }

    #[test]
    fn web_ytmusic_tab_needs_the_browser_tab_check_because_its_album_is_empty() {
        // 這台機器上實際讀到的網頁版 YouTube Music 會話：來源是「Chrome」（沒有 .exe），專輯為空，類型是音樂。
        let tab=NowPlaying{source:"Chrome".into(),title:"晴天".into(),artist:"周杰倫".into(),playing:true,playback_type:MediaKind::Music,..Default::default()};
        assert_eq!(tab.kind(),MediaKind::Unknown,"只看會話分不出它與別的網站的影片，要靠分頁名稱確認");
        // 分頁名稱確認後 read_session 會補上專輯名，走既有規則。
        let confirmed=NowPlaying{album:"YouTube Music".into(),..tab.clone()};
        assert_eq!(confirmed.kind(),MediaKind::Music);
        let video=NowPlaying{playback_type:MediaKind::Video,..confirmed.clone()};
        assert_eq!(video.kind(),MediaKind::Video,"系統明確回報影片時不改判為歌曲");
        // 自動生成的歌手頻道（" - Topic"）用的是真實來源名「Chrome」，不必另外確認。
        let topic=NowPlaying{artist:"周杰倫 - Topic".into(),..tab.clone()};
        assert_eq!(topic.kind(),MediaKind::Music);
    }

    #[test]
    fn only_plain_chromium_tabs_are_checked_against_the_tab_strip() {
        for source in ["Chrome","chrome.exe","MSEdge","msedge.exe","Brave","Opera","Vivaldi"] {assert!(is_chromium_tab_source(source),"{source}");}
        for source in ["Chrome._crx_cinhimbnkkghhklpknlkffjgod","Spotify.exe","firefox.exe","QQMusic.exe","cloudmusic.exe",""] {assert!(!is_chromium_tab_source(source),"{source}");}
    }

    #[test]
    fn ytmusic_desktop_web_app_is_music_without_album_or_media_type() {
        let song=NowPlaying{source:"Chrome._crx_cinhimbnkkghhklpknlkffjgod".into(),title:"年輪—汪蘇瀧| OUR CHANNEL COVER #80".into(),artist:"我們OUR CHANNEL".into(),playing:true,..Default::default()};
        assert!(is_ytmusic_source(&song.source));
        assert_eq!(song.kind(),MediaKind::Music,"YouTube Music 桌面版沒有專輯與播放類型時仍應識別為歌曲");
        assert!(is_ytmusic_source("chrome._crx_cinhimbnkkaeohfgghhklpknlkffjgod"));
        let video=NowPlaying{playback_type:MediaKind::Video,..song.clone()};
        assert_eq!(video.kind(),MediaKind::Video,"SMTC 明確回報影片時不改判為歌曲");
        let other_app=NowPlaying{source:"Chrome._crx_cmkncekebbebpfilplodngbpllndjkfo".into(),..song.clone()};
        assert_eq!(other_app.kind(),MediaKind::Unknown,"同一瀏覽器的其他應用程式不因此被當成歌曲");
    }

    #[test]
    fn qqmusic_is_recognised_by_old_and_new_session_names(){
        for source in ["QQMusic.exe","qqmusic","Tencent.QQMusic"] {
            assert!(is_qqmusic(source),"{source}");
            let media=NowPlaying{title:"歌".into(),source:source.into(),playback_type:MediaKind::Music,..Default::default()};
            assert!(media.is_music(),"{source} 应按音乐处理");
        }
        for source in ["Tencent.QQ","QQMusic.exe.bak","chrome.exe"] {assert!(!is_qqmusic(source),"{source}");}
        #[cfg(windows)]
        assert_eq!(music_log::player_exe("Tencent.QQMusic"),Some("QQMusic.exe"));
    }
    #[test]
    #[cfg(windows)]
    fn resource_media_metadata_cannot_feed_unbounded_text_to_the_renderer(){
        assert!(media_text(Ok(windows::core::HSTRING::from("字".repeat(4097)))).is_none());
        assert_eq!(media_text(Ok(windows::core::HSTRING::from("正常歌名"))).as_deref(),Some("正常歌名"));
    }
    /// 控制執行緒全程序只允許一個，用到它的測試需要序列。
    static CONTROL_TESTS:Mutex<()>=Mutex::new(());
    /// 封面執行緒全程序最多兩個，其中一項測試會故意把它們佔滿；用到封面執行緒的測試需要序列，否則並行時會互相搶名額而誤報。
    static ARTWORK_TESTS:Mutex<()>=Mutex::new(());
    /// 上一個測試釋放工作物件後，後臺執行緒要稍後才退出並交還名額；開始前先等名額空出來。
    fn wait_lane_idle(lane:&'static crate::resources::Lane){
        let until=std::time::Instant::now()+Duration::from_secs(5);
        while lane.active()>0 && std::time::Instant::now()<until{std::thread::sleep(Duration::from_millis(5));}
        assert_eq!(lane.active(),0,"{} 名额被其他测试长期占用",lane.name);
    }

    #[test]
    fn queued_seeks_for_the_same_player_run_only_the_latest(){
        let _serial=CONTROL_TESTS.lock().unwrap_or_else(|e|e.into_inner());wait_lane_idle(&crate::resources::CONTROL);
        let (entered,started)=std::sync::mpsc::channel();let (release,wait)=std::sync::mpsc::channel::<()>();
        let handled=Arc::new(Mutex::new(Vec::new()));let log=handled.clone();
        let worker=ControlWorker::start_with(eframe::egui::Context::default(),move|command,source|{
            if command==Transport::Toggle{let _=entered.send(());let _=wait.recv();}
            log.lock().unwrap().push((command,source.to_string()));true
        }).unwrap();
        worker.submit(Transport::Toggle,"QQMusic.exe".into()).unwrap();started.recv_timeout(Duration::from_secs(2)).unwrap();
        let mut results=Vec::new();
        for (seconds,source) in [(10.0,"QQMusic.exe"),(20.0,"QQMusic.exe"),(30.0,"QQMusic.exe"),(40.0,"Spotify.exe")] {
            results.push(worker.submit(Transport::Seek(seconds),source.into()).unwrap().unwrap());
        }
        worker.submit(Transport::Next,"QQMusic.exe".into()).unwrap();
        drop(release);
        let outcomes:Vec<bool>=results.iter().map(|rx|rx.recv_timeout(Duration::from_secs(2)).unwrap()).collect();
        assert_eq!(outcomes,[false,false,true,true],"被后续跳转覆盖的请求不执行");
        let until=std::time::Instant::now()+Duration::from_secs(2);
        while handled.lock().unwrap().len()<4 && std::time::Instant::now()<until{std::thread::sleep(Duration::from_millis(5));}
        assert_eq!(*handled.lock().unwrap(),vec![(Transport::Toggle,"QQMusic.exe".into()),(Transport::Seek(30.0),"QQMusic.exe".into()),(Transport::Seek(40.0),"Spotify.exe".into()),(Transport::Next,"QQMusic.exe".into())]);
        drop(worker);
    }

    #[test]
    fn music_volume_queue_coalesces_only_the_same_players_volume_changes(){
        let _serial=CONTROL_TESTS.lock().unwrap_or_else(|e|e.into_inner());wait_lane_idle(&crate::resources::CONTROL);
        let (entered,started)=std::sync::mpsc::channel();let (release,wait)=std::sync::mpsc::channel::<()>();
        let handled=Arc::new(Mutex::new(Vec::new()));let log=handled.clone();
        let worker=ControlWorker::start_with(eframe::egui::Context::default(),move|command,source|{
            if command==Transport::Toggle{let _=entered.send(());let _=wait.recv();}
            log.lock().unwrap().push((command,source.to_string()));true
        }).unwrap();
        worker.submit(Transport::Toggle,"QQMusic.exe".into()).unwrap();started.recv_timeout(Duration::from_secs(2)).unwrap();
        let mut results=Vec::new();
        for (command,source) in [(Transport::SetVolume(10),"QQMusic.exe"),(Transport::SetVolume(20),"QQMusic.exe"),(Transport::SetVolume(30),"cloudmusic.exe"),(Transport::SetMute(true),"QQMusic.exe")]{
            results.push(worker.submit(command,source.into()).unwrap().unwrap());
        }
        drop(release);
        let outcomes:Vec<_>=results.iter().map(|rx|rx.recv_timeout(Duration::from_secs(2)).unwrap()).collect();
        assert_eq!(outcomes,[false,true,true,true]);
        assert_eq!(*handled.lock().unwrap(),vec![(Transport::Toggle,"QQMusic.exe".into()),(Transport::SetVolume(20),"QQMusic.exe".into()),(Transport::SetVolume(30),"cloudmusic.exe".into()),(Transport::SetMute(true),"QQMusic.exe".into())]);
    }

    #[test]
    fn resource_control_queue_stays_bounded_when_the_player_is_stuck(){
        let _serial=CONTROL_TESTS.lock().unwrap_or_else(|e|e.into_inner());wait_lane_idle(&crate::resources::CONTROL);
        let (entered,started)=std::sync::mpsc::channel();let (release,wait)=std::sync::mpsc::channel::<()>();
        let worker=ControlWorker::start_with(eframe::egui::Context::default(),move|_,_|{let _=entered.send(());let _=wait.recv();true}).unwrap();
        worker.submit(Transport::Next,"player".into()).unwrap();started.recv_timeout(Duration::from_secs(2)).unwrap();
        let mut admitted=0;
        for _ in 0..10_000 {if worker.submit(Transport::Next,"player".into()).is_ok(){admitted+=1;}}
        drop(worker);drop(release);
        let until=std::time::Instant::now()+Duration::from_secs(2);
        while crate::resources::CONTROL.active()>0 && std::time::Instant::now()<until{std::thread::sleep(Duration::from_millis(5));}
        assert_eq!(admitted,8,"播放器卡住时只允许有限的排队操作");assert_eq!(crate::resources::CONTROL.active(),0);
    }
    #[test]
    fn resource_poller_stops_even_when_shared_state_is_still_owned(){
        // 取樣執行緒會建自己的封面快取並佔用封面名額。
        let _serial=ARTWORK_TESTS.lock().unwrap_or_else(|e|e.into_inner());wait_lane_idle(&crate::resources::ARTWORK);
        let state=shared();let poller=spawn_poller(state.clone(),eframe::egui::Context::default());
        poller.store(false,std::sync::atomic::Ordering::Relaxed);drop(poller);
        let until=std::time::Instant::now()+Duration::from_secs(5);
        while crate::resources::POLLER.active()>0 && std::time::Instant::now()<until{std::thread::sleep(Duration::from_millis(10));}
        assert_eq!(crate::resources::POLLER.active(),0);assert!(state.lock().is_ok());
    }
    #[test]
    #[cfg(windows)]
    fn resource_full_async_budget_prevents_starting_another_operation(){
        let permits:Vec<_>=(0..4).map(|_|crate::resources::ASYNC.acquire().unwrap()).collect();
        assert!(media_result::<bool>(||panic!("配额耗尽时不能创建 WinRT 请求")).is_none());drop(permits);
    }
    #[test]
    fn resource_reconnections_cannot_accumulate_blocked_artwork_workers(){
        let _serial=ARTWORK_TESTS.lock().unwrap_or_else(|e|e.into_inner());wait_lane_idle(&crate::resources::ARTWORK);
        use std::sync::{Condvar,atomic::{AtomicUsize,Ordering}};
        let gate=Arc::new((Mutex::new(false),Condvar::new()));
        let started=Arc::new(AtomicUsize::new(0));
        for _ in 0..30 {
            let mut cache=ArtworkCache::default();let gate=gate.clone();let started=started.clone();
            cache.poll("song".into(),move||{
                started.fetch_add(1,Ordering::SeqCst);
                let _released=gate.1.wait_while(gate.0.lock().unwrap(),|open|!*open).unwrap();None
            });
            std::thread::sleep(Duration::from_millis(5));
        }
        let count=started.load(Ordering::SeqCst);
        *gate.0.lock().unwrap()=true;gate.1.notify_all();
        assert!(count<=2,"反复断开和重连产生了 {count} 个阻塞封面线程");
    }
    #[test]
    fn resource_artwork_dimensions_are_checked_before_decoding(){
        let image=image::DynamicImage::new_rgba8(4097,1);
        let mut bytes=std::io::Cursor::new(Vec::new());image.write_to(&mut bytes,image::ImageFormat::Png).unwrap();
        assert!(decode_artwork(bytes.get_ref()).is_none(),"超大尺寸封面应在解码前拒绝");
    }

    #[test]
    fn newer_native_event_preserves_matching_system_metadata(){
        let system=NowPlaying{source:"cloudmusic.exe".into(),title:"歌曲".into(),artist:"歌手".into(),duration:120.0,event_time_ms:Some(1000),..Default::default()};
        let native=NowPlaying{artist:String::new(),duration:0.0,event_time_ms:Some(2000),playing:true,position:12.0,..system.clone()};
        for previous in ["","cloudmusic.exe"] {
            let selected=choose_media_for_source(Some(system.clone()),Some(native.clone()),previous,false).unwrap();
            assert_eq!(selected.artist,"歌手");
            assert_eq!(selected.duration,120.0);
            assert!(selected.playing);assert_eq!(selected.position,12.0);
        }
    }

    #[test]
    fn unchanged_cover_does_not_start_a_worker_on_every_poll(){
        let _serial=ARTWORK_TESTS.lock().unwrap_or_else(|e|e.into_inner());wait_lane_idle(&crate::resources::ARTWORK);
        let mut cache=ArtworkCache::default();
        let now=std::time::Instant::now();
        let calls=Arc::new(std::sync::atomic::AtomicUsize::new(0));
        for _ in 0..30 {
            let calls=calls.clone();
            cache.poll_at("same-song".into(),move ||{calls.fetch_add(1,std::sync::atomic::Ordering::SeqCst);Some(cover_bytes(eframe::egui::Color32::RED))},now);
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(cache.image.is_some(),"首张封面仍应及时加载");
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst),1,"同一封面不能每次刷新都创建线程和读取系统流");
    }

    #[test]
    fn stable_cover_is_rechecked_rarely_but_a_new_song_starts_fast(){
        let _serial=ARTWORK_TESTS.lock().unwrap_or_else(|e|e.into_inner());wait_lane_idle(&crate::resources::ARTWORK);
        let mut cache=ArtworkCache::default();
        let now=std::time::Instant::now();
        for _ in 0..3 {cache.get("song".into(),||Some(cover_bytes(eframe::egui::Color32::RED)));}
        assert_eq!(cache.unchanged,2);
        cache.poll_at("song".into(),||None,now);
        assert_eq!(cache.next_poll,Some(now+Duration::from_millis(2000)),"刚拿到封面时仍短间隔复查，接住迟到的真实封面");
        cache.pending=false;cache.next_poll=None;cache.get("song".into(),||Some(cover_bytes(eframe::egui::Color32::RED)));
        cache.poll_at("song".into(),||None,now);
        assert_eq!(cache.next_poll,Some(now+Duration::from_secs(30)),"连续三次相同后放慢到 30 秒");
        cache.get("song".into(),||Some(cover_bytes(eframe::egui::Color32::BLUE)));assert_eq!(cache.unchanged,0,"封面变化后恢复快速复查");
        cache.get("next".into(),||None);assert_eq!(cache.unchanged,0);assert!(cache.next_poll.is_none(),"切歌立即读取新封面");
    }

    #[test]
    fn changing_tracks_reuses_the_cover_worker_without_waiting_for_old_backoff(){
        let _serial=ARTWORK_TESTS.lock().unwrap_or_else(|e|e.into_inner());wait_lane_idle(&crate::resources::ARTWORK);
        let mut cache=ArtworkCache::default();let mut threads=std::collections::HashSet::new();
        for song in ["first","second","third"] {
            let (tx,rx)=std::sync::mpsc::channel();
            cache.poll(song.into(),move||{tx.send(std::thread::current().id()).unwrap();Some(cover_bytes(eframe::egui::Color32::BLUE))});
            threads.insert(rx.recv_timeout(Duration::from_secs(2)).expect("切歌后应立即读取新封面"));
            let start=std::time::Instant::now();
            while cache.image.is_none(){
                assert!(start.elapsed()<Duration::from_secs(2));
                std::thread::sleep(Duration::from_millis(5));cache.poll(song.into(),||None);
            }
        }
        assert_eq!(threads.len(),1,"连续切歌应复用同一个读取线程");
    }

    #[test]
    fn idle_sampling_slows_down_but_stays_within_two_seconds(){
        assert_eq!(idle_interval(POLL_FAST.as_millis() as u32),1000);
        assert_eq!(idle_interval(POLL_LYRICS.as_millis() as u32),2000);
        assert_eq!(idle_interval(POLL_BACKGROUND.as_millis() as u32),2000);
        assert_eq!(idle_interval(u32::MAX),2000);
    }

    #[cfg(windows)]
    #[test]
    fn idle_cover_reset_preserves_media_events_until_sampling_stops(){
        let mut cache=ArtworkCache{events:Some(MediaEvents::new()),key:"旧封面".into(),..Default::default()};
        cache.clear(true);
        assert!(cache.key.is_empty());
        assert!(cache.events.is_some(),"空闲时要保留事件监听，才能唤醒采样线程");
        cache.clear(false);
        assert!(cache.events.is_none(),"停用采样时应注销事件监听");
    }

    #[cfg(windows)]
    #[test]
    fn failed_event_registration_removes_preceding_tokens(){
        let removed=std::cell::RefCell::new(Vec::new());
        let register=|value|move ||Ok(EventToken{Value:value});
        let remove=|token:EventToken|{removed.borrow_mut().push(token.Value);Ok(())};
        let fail=||Err(windows::core::Error::from_hresult(windows::Win32::Foundation::E_FAIL));
        assert!(register_media_events([(&register(1),&remove),(&register(2),&remove),(&fail,&remove)]).is_err());
        assert_eq!(*removed.borrow(),[1,2]);
    }

    #[test]
    fn event_mode_slows_only_sources_that_send_system_events(){
        let fast=POLL_FAST.as_millis() as u32;
        assert_eq!(event_interval(fast,false,"QQMusic.exe"),1000,"系统会话的变化由事件唤醒，定时检查只需兜底");
        assert_eq!(event_interval(fast,false,"汽水音乐"),1000);
        for source in ["kugou","cloudmusic.exe","bodian_pc.exe","kwmusic.exe"] {
            assert_eq!(event_interval(fast,false,source),fast,"{source} 的进度靠读内存，没有事件，保持原间隔");
        }
        assert_eq!(event_interval(2000,false,"QQMusic.exe"),2000,"本来就更慢的不变快");
        assert_eq!(event_interval(fast,true,""),3000,"没在播放时播放器开始放歌也会发事件");
    }

    #[test]
    #[ignore="需要本机存在媒体会话；只读验证关闭音乐页后停止采样、重新打开后恢复"]
    fn live_media_sampling_can_be_disabled_and_resumed(){
        let state=shared();let enabled=spawn_poller(state.clone(),eframe::egui::Context::default());
        let wait=|present:bool|{
            let start=std::time::Instant::now();
            while state.lock().unwrap().title.is_empty()==present {
                assert!(start.elapsed()<Duration::from_secs(10),"媒体采样开关没有生效");
                std::thread::sleep(Duration::from_millis(100));
            }
        };
        wait(true);enabled.store(false,std::sync::atomic::Ordering::Relaxed);wait(false);
        std::thread::sleep(Duration::from_millis(500));assert!(state.lock().unwrap().title.is_empty());
        enabled.store(true,std::sync::atomic::Ordering::Relaxed);wait(true);
    }




    #[test]
    fn native_pause_and_loading_do_not_select_another_paused_player(){
        let native=NowPlaying{source:"cloudmusic.exe".into(),title:"网易云歌曲".into(),artist:"歌手".into(),..Default::default()};
        for source in ["QQMusic.exe","kugou","汽水音乐"] {
            let other=NowPlaying{source:source.into(),title:"其他歌曲".into(),artist:"歌手".into(),..Default::default()};
            assert_eq!(choose_media_for_source(Some(other.clone()),Some(native.clone()),"cloudmusic.exe",false).unwrap().source,"cloudmusic.exe","暂停后必须仍能控制原播放器");
            assert!(choose_media_for_source(Some(other.clone()),None,"cloudmusic.exe",true).is_none(),"加载期间不能把按钮指向其他播放器");
            assert_eq!(choose_media_for_source(Some(other.clone()),None,"cloudmusic.exe",false).unwrap().source,source,"退出后允许回到系统会话");
            let mut playing=other;playing.playing=true;
            assert_eq!(choose_media_for_source(Some(playing),Some(native.clone()),"cloudmusic.exe",false).unwrap().source,source,"其他客户端开始播放时应正常切换");
        }
    }

    #[test]
    fn slow_cover_does_not_block_metadata_or_replace_a_new_song(){
        let _serial=ARTWORK_TESTS.lock().unwrap_or_else(|e|e.into_inner());wait_lane_idle(&crate::resources::ARTWORK);
        let mut cache=ArtworkCache::default();
        let (release,wait)=std::sync::mpsc::channel();
        let start=std::time::Instant::now();
        let unblock=std::thread::spawn(move ||{std::thread::sleep(Duration::from_millis(150));release.send(()).unwrap();});
        assert!(cache.poll("old".into(),move ||{wait.recv().unwrap();Some(cover_bytes(eframe::egui::Color32::RED))}).is_none());
        assert!(start.elapsed()<Duration::from_millis(100),"封面读取不能阻塞歌曲刷新");
        assert!(cache.poll("new".into(),||None).is_none());
        unblock.join().unwrap();
        std::thread::sleep(Duration::from_millis(30));
        assert!(cache.poll("new".into(),||None).is_none(),"旧歌曲的迟到封面不能覆盖新歌曲");
    }

    #[test]
    fn netease_song_id_survives_a_lead_artist_only_system_session(){
        // #202：系统会话只报主艺人，网易云日志有完整署名和歌曲 ID；选系统会话时也要带上 ID，才能按 ID 取词。
        let system=NowPlaying{source:"cloudmusic.exe".into(),title:"Loop".into(),artist:"雄之助".into(),playing:true,event_time_ms:Some(2),..Default::default()};
        let native=NowPlaying{source:"cloudmusic.exe".into(),title:"Loop".into(),artist:"雄之助、WaMi".into(),playing:true,song_id:Some(1822506511),duration:185.0,event_time_ms:Some(1),..Default::default()};
        let media=choose_media(Some(system.clone()),Some(native.clone())).unwrap();
        assert_eq!((media.song_id,media.duration),(Some(1822506511),185.0));
        let other=NowPlaying{artist:"RHYM".into(),..native};
        assert_eq!(choose_media(Some(system),Some(other)).unwrap().song_id,None,"不同歌手的同名歌不能借用 ID");
    }

    #[test]
    fn native_cover_survives_a_missing_system_thumbnail(){
        let cover=Arc::new(eframe::egui::ColorImage::new([2,2],eframe::egui::Color32::BLUE));
        let native=NowPlaying{source:"cloudmusic.exe".into(),title:"歌曲".into(),artist:"歌手".into(),playing:true,artwork:Some(cover.clone()),..Default::default()};
        let mut system=native.clone();system.artwork=None;
        assert!(Arc::ptr_eq(choose_media(Some(system),Some(native)).unwrap().artwork.as_ref().expect("系统封面缺失时应保留原生封面"),&cover));
    }

    #[test]
    fn other_music_clients_keep_their_own_covers_when_netease_is_open(){
        let cover=Arc::new(eframe::egui::ColorImage::new([2,2],eframe::egui::Color32::RED));
        let native=NowPlaying{source:"cloudmusic.exe".into(),title:"网易云歌曲".into(),artist:"歌手".into(),playing:true,
            artwork:Some(Arc::new(eframe::egui::ColorImage::new([2,2],eframe::egui::Color32::BLUE))),..Default::default()};
        for source in ["SodaMusic.exe","KuGou.exe","QQMusic.exe","Spotify.exe"]{
            let system=NowPlaying{source:source.into(),title:"当前歌曲".into(),artist:"歌手".into(),playing:true,artwork:Some(cover.clone()),..Default::default()};
            let selected=choose_media(Some(system.clone()),Some(native.clone())).unwrap();
            assert_eq!(selected.source,source);assert!(Arc::ptr_eq(selected.artwork.as_ref().unwrap(),&cover));
            let mut paused=system;paused.playing=false;let mut native_paused=native.clone();native_paused.playing=false;
            assert!(Arc::ptr_eq(choose_media(Some(paused),Some(native_paused)).unwrap().artwork.as_ref().unwrap(),&cover));
            assert_eq!(choose_media(None,Some(native.clone())).unwrap().source,"cloudmusic.exe");
        }
    }

    #[test]
    fn native_music_recovers_after_the_previous_player_closes(){
        let netease=NowPlaying{source:"cloudmusic.exe".into(),title:"歌曲".into(),artist:"歌手".into(),playing:true,position:42.0,duration:240.0,..Default::default()};
        assert_eq!(choose_media(None,Some(netease.clone())).unwrap().source,"cloudmusic.exe","网易云未注册 SMTC 时仍应接回正在播放的歌曲");
        let old=NowPlaying{source:"SodaMusic.exe".into(),title:"上一首".into(),artist:"歌手".into(),..Default::default()};
        assert_eq!(choose_media(Some(old.clone()),Some(netease.clone())).unwrap().source,"cloudmusic.exe","旧客户端的暂停会话不能挡住正在播放的网易云");
        let mut current=old.clone();current.playing=true;
        assert_eq!(choose_media(Some(current),Some(netease)).unwrap().source,"SodaMusic.exe","正常播放的系统当前会话应保持优先");
        assert!(choose_media(None,None).is_none(),"播放器全部退出后不能残留歌曲");
    }

    #[test]
    fn bodian_native_metadata_is_not_merged_into_a_netease_session(){
        let system=NowPlaying{source:"cloudmusic.exe".into(),title:"同名歌曲".into(),artist:"歌手".into(),playing:true,..Default::default()};
        let native=NowPlaying{source:"bodian_pc.exe".into(),song_id:Some(123),duration:240.0,..system.clone()};
        let chosen=choose_media(Some(system.clone()),Some(native.clone())).unwrap();
        assert_eq!(chosen.source,"cloudmusic.exe");assert_eq!(chosen.song_id,None);assert_eq!(chosen.duration,0.0);
        let mut paused=system;paused.playing=false;
        assert_eq!(choose_media(Some(paused),Some(native)).unwrap().source,"bodian_pc.exe");
    }

    fn cover_bytes(color:eframe::egui::Color32)->Vec<u8> {
        let image=image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(2,2,image::Rgba(color.to_array())));
        let mut bytes=std::io::Cursor::new(Vec::new());
        image.write_to(&mut bytes,image::ImageFormat::Png).unwrap();
        bytes.into_inner()
    }

    #[test]
    fn known_music_clients_accept_missing_artist_but_not_video(){
        for source in ["kugou","QQMusic.exe","cloudmusic.exe","汽水音乐","SodaMusic.exe","Spotify.exe","SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify","kwmusic.exe","bodian_pc.exe","AppleMusic.exe","AppleInc.AppleMusicWin_nzyj5cx40ttqa!App"] {
            let mut media=NowPlaying{source:source.into(),title:"歌曲".into(),playback_type:MediaKind::Music,..Default::default()};
            assert!(media.is_music(),"{source} 缺少歌手时仍应显示歌曲");
            media.playback_type=MediaKind::Video;assert!(!media.is_music());
        }
        assert!(is_spotify("Spotify.exe"));
        assert!(is_spotify("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"));
        assert!(!is_spotify("msedge.exe"));
    }

    #[cfg(windows)]
    #[test]
    fn transient_system_failure_is_not_the_same_as_player_exit(){
        let mut cache=ArtworkCache::default();let start=std::time::Instant::now();
        let media=NowPlaying{title:"歌".into(),source:"QQMusic.exe".into(),playback_type:MediaKind::Music,..Default::default()};
        cache.system_result(Ok(Some(media)),start);
        assert_eq!(cache.system_result(Err(()),start+Duration::from_secs(1)).unwrap().title,"歌");
        assert!(cache.system_result(Err(()),start+Duration::from_secs(3)).is_none());
        cache.system_result(Ok(None),start+Duration::from_secs(3));
        assert!(cache.system_result(Err(()),start+Duration::from_secs(4)).is_none());
    }

    #[test]
    fn active_music_wins_over_video_and_stale_paused_sessions(){
        let music=NowPlaying{source:"QQMusic.exe".into(),title:"歌".into(),playback_type:MediaKind::Music,playing:true,..Default::default()};
        let video=NowPlaying{source:"Chrome".into(),title:"视频".into(),playback_type:MediaKind::Video,playing:true,..Default::default()};
        let paused=NowPlaying{playing:false,..music.clone()};
        for sessions in [vec![video.clone(),paused.clone(),music.clone()],vec![paused.clone(),music.clone(),video.clone()]] {
            let selected=sessions.iter().min_by_key(|m|media_rank(m)).unwrap();assert!(selected.is_music() && selected.playing);
        }
        assert!(choose_media(Some(video),Some(paused)).unwrap().is_music());
    }

    #[test]
    fn qq_session_dropouts_and_duration_rounding_keep_one_track(){
        let start=std::time::Instant::now();let mut memory=MediaMemory::default();
        let song=NowPlaying{source:"QQMusic.exe".into(),title:"灰色的夜".into(),artist:"歌手".into(),duration:240.4,playing:true,playback_type:MediaKind::Music,..Default::default()};
        for step in 0..1440 {
            let mut sample=match step%3 {
                0=>song.clone(),
                1=>NowPlaying::default(),
                _=>NowPlaying{duration:240.6,..song.clone()},
            };
            memory.update(&mut sample,start+Duration::from_millis(step*250));
            assert_eq!(sample.title,song.title,"短暂丢失会话不能让歌词条反复收起");
            assert_eq!(sample.duration,song.duration,"时长舍入抖动不能重新取词");
        }
        let mut paused=NowPlaying{playing:false,..song.clone()};
        memory.update(&mut paused,start+Duration::from_secs(360));assert!(!paused.playing);
        let mut gone=NowPlaying::default();
        memory.update(&mut gone,start+Duration::from_secs(363));assert!(gone.title.is_empty());
        let mut next=NowPlaying{title:"下一首".into(),..song};
        memory.update(&mut next,start+Duration::from_secs(364));assert_eq!(next.title,"下一首");
    }

    #[test]
    fn metadata_gap_does_not_clear_lyrics_or_hide_loop_reset(){
        let start=std::time::Instant::now();let mut memory=MediaMemory::default();
        let full=NowPlaying{source:"QQMusic.exe".into(),title:"歌".into(),artist:"歌手".into(),duration:120.0,position:119.0,playing:true,playback_type:MediaKind::Music,..Default::default()};
        memory.update(&mut full.clone(),start);
        let mut gap=NowPlaying{artist:String::new(),duration:0.0,position:0.0,..full.clone()};
        memory.update(&mut gap,start+Duration::from_secs(1));assert_eq!(gap.artist,"歌手");assert_eq!(gap.duration,120.0);assert_eq!(gap.position,0.0);
        let mut expired=NowPlaying{artist:String::new(),duration:0.0,..full.clone()};
        memory.update(&mut expired,start+Duration::from_secs(3));assert!(expired.artist.is_empty());
        let mut other=NowPlaying{title:"另一首".into(),artist:String::new(),duration:0.0,..full};
        memory.update(&mut other,start+Duration::from_millis(1500));assert!(other.artist.is_empty());
        memory.update(&mut NowPlaying::default(),start+Duration::from_secs(4));assert!(memory.last.is_none());
    }

    #[test]
    fn netease_keeps_song_id_when_smtc_spells_artists_differently(){
        let system=NowPlaying{source:"cloudmusic.exe".into(),title:"歌曲".into(),artist:"甲 / 乙".into(),playing:true,duration:200.0,event_time_ms:Some(3000),playback_type:MediaKind::Music,..Default::default()};
        let native=NowPlaying{artist:"乙/甲".into(),song_id:Some(42),event_time_ms:Some(1000),..system.clone()};
        assert_eq!(choose_media(Some(system.clone()),Some(native)).unwrap().song_id,Some(42),"SMTC 较新时也要沿用网易云日志里的歌曲 ID");
        let start=std::time::Instant::now();let mut memory=MediaMemory::default();
        memory.update(&mut NowPlaying{song_id:Some(42),..system.clone()},start);
        let mut later=system.clone();memory.update(&mut later,start+Duration::from_millis(500));
        assert_eq!(later.song_id,Some(42),"短暂缺少 song_id 不能被当作换歌");
        let mut other=NowPlaying{song_id:Some(43),..system};memory.update(&mut other,start+Duration::from_secs(1));
        assert_eq!(other.song_id,Some(43));
    }

    #[test]
    fn netease_reconciliation_uses_event_time_not_poll_time(){
        let system=NowPlaying{source:"cloudmusic.exe".into(),title:"新歌".into(),artist:"歌手".into(),playing:true,event_time_ms:Some(2000),..Default::default()};
        let mut native=NowPlaying{title:"旧歌".into(),event_time_ms:Some(1000),..system.clone()};
        assert_eq!(choose_media(Some(system.clone()),Some(native.clone())).unwrap().title,"新歌");
        native.event_time_ms=Some(3000);native.title="最新歌曲".into();
        assert_eq!(choose_media(Some(system),Some(native)).unwrap().title,"最新歌曲");
    }

    #[test]
    fn stale_netease_metadata_does_not_replace_new_system_track(){
        let old=NowPlaying{source:"cloudmusic.exe".into(),title:"旧歌".into(),artist:"歌手".into(),..Default::default()};
        let new=NowPlaying{title:"新歌".into(),playing:true,..old.clone()};
        let result=choose_media(Some(new),Some(old)).unwrap();assert_eq!(result.title,"新歌");assert!(result.playing);
    }

    #[test]
    fn kugou_music_without_artist_is_still_a_song(){
        let mut np=NowPlaying{source:"kugou".into(),title:"想你就写信 (你说想哭就弹琴)".into(),playing:true,playback_type:MediaKind::Music,..Default::default()};
        assert!(np.is_music(),"酷狗漏报歌手不能清空正在播放的音乐");
        np.playback_type=MediaKind::Video;assert!(!np.is_music());
        np.playback_type=MediaKind::Music;np.title.clear();assert!(!np.is_music());
    }

    #[test]
    fn media_kind_checks_video_type_before_song_metadata(){
        let mut np=NowPlaying{title:"Video title".into(),artist:"Video author".into(),playback_type:MediaKind::Video,..Default::default()};
        assert_eq!(np.kind(),MediaKind::Video);
        np.playback_type=MediaKind::Music;np.title="小唐的Token的抖音 - 抖音".into();
        assert_eq!(np.kind(),MediaKind::Video,"浏览器错误上报音乐类型时仍应识别明确的视频标题");
        np.title="Movie - YouTube".into();assert_eq!(np.kind(),MediaKind::Video);
        np.title="阿拉斯加海湾".into();np.artist="蓝心羽".into();assert!(np.is_music());
        np.artist.clear();assert_eq!(np.kind(),MediaKind::Unknown,"只有页面标题不能确认是歌曲");
    }

    #[test]
    fn browser_video_authors_are_not_enough_to_identify_a_song(){
        let mut np=NowPlaying{title:"A video".into(),artist:"Video creator".into(),source:"Chrome".into(),playback_type:MediaKind::Music,..Default::default()};
        assert_eq!(np.kind(),MediaKind::Unknown);
        np.album="YouTube".into();assert_eq!(np.kind(),MediaKind::Video);
        np.title="阿拉斯加海湾".into();np.artist="蓝心羽".into();np.album="阿拉斯加海湾".into();
        assert_eq!(np.kind(),MediaKind::Music,"网易云网页版的完整歌曲元数据仍应识别为音乐");
        np.source="Spotify.exe".into();np.album.clear();assert_eq!(np.kind(),MediaKind::Music,"音乐客户端不强制要求专辑信息");
    }

    #[test]
    fn artwork_cache_retries_late_images_and_clears_on_song_change(){
        let mut cache=ArtworkCache::default();
        assert!(cache.get("first".into(),||None).is_none());
        let first=cache.get("first".into(),||Some(cover_bytes(eframe::egui::Color32::RED))).unwrap();
        let cached=cache.get("first".into(),||Some(cover_bytes(eframe::egui::Color32::RED))).unwrap();
        assert!(Arc::ptr_eq(&first,&cached));
        let missing=cache.get("first".into(),||None).unwrap();
        assert!(Arc::ptr_eq(&first,&missing),"短暂缺失时应保留当前歌曲封面");
        let invalid=cache.get("first".into(),||Some(b"invalid image".to_vec())).unwrap();
        assert!(Arc::ptr_eq(&first,&invalid),"损坏的缩略图不应清空当前有效封面");
        assert!(cache.get("second".into(),||None).is_none(),"切歌后不能保留上一首封面");
    }

    #[test]
    fn artwork_cache_replaces_a_temporary_cover_on_the_same_song(){
        let mut cache=ArtworkCache::default();
        let temporary=cache.get("song".into(),||Some(cover_bytes(eframe::egui::Color32::RED))).unwrap();
        // 網頁可能先提供佔點陣圖，隨後才釋出真實封面。
        let actual=cache.get("song".into(),||Some(cover_bytes(eframe::egui::Color32::BLUE))).unwrap();
        assert!(!Arc::ptr_eq(&temporary,&actual),"同一首歌的真实封面到达后必须替换占位图");
        assert_eq!(actual.pixels[0],eframe::egui::Color32::BLUE);
    }

    #[test]
    fn artwork_decodes_png_jpeg_webp_and_rejects_invalid_bytes(){
        let original=image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(600,300,image::Rgb([24,120,210])));
        for format in [image::ImageFormat::Png,image::ImageFormat::Jpeg,image::ImageFormat::WebP] {
            let mut bytes=std::io::Cursor::new(Vec::new());
            original.write_to(&mut bytes,format).unwrap();
            let decoded=decode_artwork(bytes.get_ref()).unwrap();
            assert_eq!(decoded.size,[256,128]);
            assert!(decoded.pixels.iter().all(|p|p.a()==255));
        }
        assert!(decode_artwork(b"invalid image").is_none());
    }

    #[cfg(windows)]
    #[test]
    #[ignore="会连续切换当前播放器的四首歌曲，仅用于本机验收"]
    fn live_rapid_track_changes(){
        let state=shared();let _poller=spawn_poller(state.clone(),eframe::egui::Context::default());
        std::thread::sleep(Duration::from_secs(2));
        let first=state.lock().unwrap().clone();
        assert!(first.is_music() && first.playing,"请先播放音乐");
        let expected=std::env::var("DAOZAI_EXPECT_SOURCE").expect("请指定实测客户端").to_lowercase();
        assert!(first.source.to_lowercase().contains(&expected),"正在播放的客户端不符：{}",first.source);
        for _ in 0..4 {
            control(Transport::Next,&first.source);
            std::thread::sleep(Duration::from_millis(400));
        }
        let start=std::time::Instant::now();
        let mut requested=String::new();
        let mut result=None;
        let mut fetched=None;
        let mut observed=String::new();
        let mut stable_since=std::time::Instant::now();
        loop {
            let media=state.lock().unwrap().clone();
            let key=format!("{}|{}|{}|{:.0}|{:?}",media.source,media.title,media.artist,media.duration,media.song_id);
            if observed!=key {observed=key.clone();stable_since=std::time::Instant::now();}
            if media.source==first.source && media.title!=first.title && requested!=key && stable_since.elapsed()>Duration::from_secs(2) {
                requested=key;
                println!("取词：{} / {} 时长={:.0}",media.title,media.artist,media.duration);
                fetched=None;
                let (tx,rx)=std::sync::mpsc::channel();result=Some(rx);
                let song=media.clone();
                std::thread::spawn(move ||{let _=tx.send(crate::lyrics::fetch_for_source(&song.source,&song.title,&song.artist,song.duration,song.song_id));});
            }
            if let Some(outcome)=result.as_ref().and_then(|rx|rx.try_recv().ok()) {
                match outcome {Ok(lyrics)=>fetched=Some(lyrics),Err(error)=>println!("取词结果：{error:?}")}
            }
            let lyrics=fetched.clone();
            if media.source==first.source && media.title!=first.title && stable_since.elapsed()>Duration::from_secs(2) && media.artwork.is_some() && lyrics.as_ref().is_some_and(|l|l.synced) {
                println!("连续切歌后 {:.2}s：客户端={} 歌曲={} 封面已就绪 歌词={}行",start.elapsed().as_secs_f64(),media.source,media.title,lyrics.unwrap().lines.len());
                break;
            }
            assert!(start.elapsed()<Duration::from_secs(20),"切歌后未恢复：{} cover={}",media.title,media.artwork.is_some());
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    #[cfg(windows)]
    #[test]
    #[ignore="按指定来源发送一次播放控制，仅用于本机验收"]
    fn live_client_transport(){
        let source=std::env::var("DAOZAI_CONTROL_SOURCE").unwrap();
        let cmd=match std::env::var("DAOZAI_CONTROL").unwrap().as_str(){"next"=>Transport::Next,"prev"=>Transport::Prev,"toggle"=>Transport::Toggle,_=>panic!("未知控制")};
        control(cmd,&source);
    }

    #[cfg(windows)]
    #[test]
    #[ignore="真实客户端进度跳转验收；结束后恢复位置，需要 DAOZAI_CONTROL_SOURCE"]
    fn live_client_seek(){
        use windows::Win32::{Foundation::POINT,UI::WindowsAndMessaging::{GetCursorPos,GetForegroundWindow}};
        let _apartment=init_winrt();
        let source=std::env::var("DAOZAI_CONTROL_SOURCE").unwrap();
        let manager=media_result(windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager::RequestAsync).unwrap();
        let snapshot=||{
            let mut rows=Vec::new();
            for session in manager.GetSessions().unwrap(){
                if let Some((media,_))=read_session(&session,&mut ArtworkCache::default()) {rows.push(media);}
            }
            if let Some(media)=netease_playback::Reader::default().poll(){rows.retain(|m|!m.source.eq_ignore_ascii_case("cloudmusic.exe"));rows.push(media);}
            rows
        };
        let before=snapshot();
        let first=before.iter().find(|m|m.source.eq_ignore_ascii_case(&source)).expect("请先打开指定播放器并载入歌曲");
        println!("before {} position={:.2} playing={}",first.source,first.position,first.playing);
        let start=std::time::Instant::now();
        let foreground=unsafe{GetForegroundWindow()};let mut cursor=POINT::default();unsafe{GetCursorPos(&mut cursor).unwrap();}
        let mut success=true;
        for target in [first.duration*0.23,first.duration*0.67] {
            let ok=seek(target,&source);
            let after=snapshot();let current=after.iter().find(|m|m.source.eq_ignore_ascii_case(&source)).unwrap();
            println!("{source} target={target:.2} actual={:.2} playing={} confirmed={ok}",current.position,current.playing);
            success &= ok && current.title==first.title && current.playing==first.playing && (current.position-target).abs()<4.0;
            for other in before.iter().filter(|m|!m.source.eq_ignore_ascii_case(&source)) {
                let next=after.iter().find(|m|m.source==other.source).unwrap();
                let expected=other.position+if other.playing{start.elapsed().as_secs_f64()}else{0.0};
                success &= next.title==other.title && next.playing==other.playing && (next.position-expected).abs()<4.0;
            }
        }
        let restore=(first.position+if first.playing{start.elapsed().as_secs_f64()}else{0.0}).min(first.duration-1.0);
        let restored=seek(restore,&source);
        let mut after_cursor=POINT::default();unsafe{GetCursorPos(&mut after_cursor).unwrap();}
        println!("restore={restore:.2} confirmed={restored}; foreground_unchanged={} cursor_unchanged={}",unsafe{GetForegroundWindow()}==foreground,cursor==after_cursor);
        assert!(success && restored,"实际进度、播放状态或其他客户端状态不符合预期");
        assert_eq!(unsafe{GetForegroundWindow()},foreground,"跳转不能抢占前台");
        assert_eq!(cursor,after_cursor,"跳转不能移动系统鼠标");
    }

    #[cfg(windows)]
    #[test]
    #[ignore="需要网易云及其他播放器同时运行，验证控制不串台"]
    fn live_netease_controls_are_isolated(){
        let _apartment=init_winrt();
        let snapshot=||{
            let mgr=media_result(windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager::RequestAsync).unwrap();
            let mut rows=Vec::new();
            for session in mgr.GetSessions().unwrap() {
                let source=session.SourceAppUserModelId().unwrap().to_string();
                if source.eq_ignore_ascii_case("cloudmusic.exe"){continue;}
                let props=media_result(||session.TryGetMediaPropertiesAsync()).unwrap();
                rows.push((source,props.Title().unwrap().to_string(),session.GetPlaybackInfo().unwrap().PlaybackStatus().unwrap().0));
            }
            rows.sort();rows
        };
        let mut reader=netease_playback::Reader::default();
        for command in [Transport::Next,Transport::Prev,Transport::Toggle,Transport::Toggle] {
            std::thread::sleep(Duration::from_millis(600));
            let before=reader.poll().expect("请先打开网易云并载入歌曲");
            let others=snapshot();
            let foreground=unsafe {windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow()};
            control(command,"cloudmusic.exe");
            let start=std::time::Instant::now();
            loop {
                std::thread::sleep(Duration::from_millis(100));
                assert_eq!(snapshot(),others,"网易云控制不能改变其他客户端的歌曲或播放状态");
                assert!(start.elapsed()<Duration::from_secs(8),"网易云没有响应 {command:?}");
                let Some(after)=reader.poll() else{continue;};
                let changed=match command {Transport::Toggle=>after.playing!=before.playing,_=>after.song_id!=before.song_id};
                if changed {println!("{command:?}：{} -> {}，playing={}，其他客户端未变化",before.title,after.title,after.playing);break;}
            }
            assert_eq!(unsafe {windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow()},foreground,"后台控制不能抢占焦点");
        }
    }

    #[cfg(windows)]
    #[test]
    #[ignore="暂停指定客户端之外的系统媒体会话，隔离本机播放验收"]
    fn live_pause_other_clients(){
        let _apartment=init_winrt();
        let keep=std::env::var("DAOZAI_CONTROL_SOURCE").unwrap();
        let manager=media_result(windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager::RequestAsync).unwrap();
        for session in manager.GetSessions().unwrap() {
            let source=session.SourceAppUserModelId().unwrap().to_string();
            if source!=keep {
                println!("暂停 {source}: {:?}",media_result(||session.TryPauseAsync()));
            }
        }
    }

    #[cfg(windows)]
    #[test]
    #[ignore="需要读取当前系统媒体会话"]
    fn live_sessions_metadata(){
        let _apartment=init_winrt();
        let manager=windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager::RequestAsync().unwrap().get().unwrap();
        for session in manager.GetSessions().unwrap() {
            let props=session.TryGetMediaPropertiesAsync().unwrap().get().unwrap();
            println!("source={} title={} artist={} type={:?} state={:?} duration={:?}",session.SourceAppUserModelId().unwrap(),props.Title().unwrap(),props.Artist().unwrap(),props.PlaybackType().ok().and_then(|kind|kind.Value().ok()),session.GetPlaybackInfo().unwrap().PlaybackStatus(),session.GetTimelineProperties().unwrap().EndTime());
        }
    }


    #[cfg(windows)]
    #[test]
    #[ignore="验证酷狗实际前进、后退及跳转后歌词，需保持酷狗播放"]
    fn live_kugou_seek_changes_actual_position(){
        let _apartment=init_winrt();let mut cache=ArtworkCache::default();
        let first=query(&mut cache).unwrap();assert_eq!(first.source,"kugou");
        let foreground=unsafe{windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow()};
        for target in [15.0,42.0,6.0] {
            control(Transport::Seek(target),&first.source);
            let start=std::time::Instant::now();
            loop {
                std::thread::sleep(Duration::from_millis(100));
                let media=query(&mut cache).unwrap();
                assert_eq!(media.title,first.title);
                if (media.position-target).abs()<2.5 {
                    let lyrics=crate::lyrics::fetch_for_source(&media.source,&media.title,&media.artist,media.duration,media.song_id).unwrap();
                    assert!(lyrics.synced);println!("跳转 {target:.0}s，实际 {:.2}s，歌词 {} 行",media.position,lyrics.lines.len());break;
                }
                assert!(start.elapsed()<Duration::from_secs(4),"酷狗未执行跳转：目标={target}，实际={}",media.position);
            }
            assert_eq!(unsafe{windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow()},foreground,"跳转不应抢占前台");
        }
    }


    #[cfg(windows)]
    #[test]
    #[ignore="需要指定 DAOZAI_EXPECT_SOURCE，并在本机播放该客户端的音乐"]
    fn live_music_client_cover_lyrics_and_progress(){
        let expected=std::env::var("DAOZAI_EXPECT_SOURCE").expect("请指定实测客户端").to_lowercase();
        let state=shared();let _poller=spawn_poller(state.clone(),eframe::egui::Context::default());
        let start=std::time::Instant::now();
        let first=loop{
            let media=state.lock().unwrap().clone();
            if media.source.to_lowercase().contains(&expected) && media.playing && media.artwork.is_some(){break media;}
            assert!(start.elapsed()<Duration::from_secs(15),"客户端未就绪：source={} title={} playing={} cover={}",media.source,media.title,media.playing,media.artwork.is_some());
            std::thread::sleep(Duration::from_millis(100));
        };
        let position=|media:&NowPlaying|media.position+if media.playing{media.sampled_at.map_or(0.0,|at|at.elapsed().as_secs_f64())}else{0.0};
        let before=position(&first);
        let lyrics=crate::lyrics::fetch_for_source(&first.source,&first.title,&first.artist,first.duration,first.song_id).expect("未取得歌词");
        assert!(lyrics.synced && !lyrics.lines.is_empty(),"未取得同步歌词");
        std::thread::sleep(Duration::from_secs(4));
        let next=state.lock().unwrap().clone();let after=position(&next);
        assert_eq!((&next.source,&next.title),(&first.source,&first.title),"采样期间切歌，请重新实测");
        assert!(next.playing && after>before+2.0,"播放进度没有推进：{before:.2} -> {after:.2}");
        let cover=next.artwork.expect("播放中封面消失");
        println!("客户端={} 歌曲={} 歌手={} 封面={}x{} 歌词={}行 进度={before:.2}->{after:.2} 歌词行={:?}->{:?}",
            first.source,first.title,first.artist,cover.size[0],cover.size[1],lyrics.lines.len(),lyrics.index_at(before as f32),lyrics.index_at(after as f32));
    }

    #[cfg(windows)]
    #[test]
    #[ignore="验证指定实际客户端的切歌、暂停和恢复，不依赖在线歌词服务"]
    fn live_playback_switch_pause_progress(){
        let expected=std::env::var("DAOZAI_EXPECT_SOURCE").unwrap().to_lowercase();
        let state=shared();let _poller=spawn_poller(state.clone(),eframe::egui::Context::default());
        let wait=|predicate:&dyn Fn(&NowPlaying)->bool|{
            let start=std::time::Instant::now();loop {
                let media=state.lock().unwrap().clone();
                if media.source.to_lowercase().contains(&expected) && predicate(&media){break media;}
                assert!(start.elapsed()<Duration::from_secs(15),"客户端状态没有就绪：{} / {} playing={}",media.source,media.title,media.playing);
                std::thread::sleep(Duration::from_millis(100));
            }
        };
        let first=wait(&|m|m.is_music() && m.playing && m.artwork.is_some());
        control(Transport::Next,&first.source);
        let next=wait(&|m|m.title!=first.title && m.playing && m.artwork.is_some());
        control(Transport::Toggle,&next.source);let paused=wait(&|m|!m.playing);
        std::thread::sleep(Duration::from_millis(700));assert!(!state.lock().unwrap().playing);
        control(Transport::Toggle,&paused.source);let playing=wait(&|m|m.playing);
        let position=|m:&NowPlaying|m.position+m.sampled_at.map_or(0.0,|at|at.elapsed().as_secs_f64());
        let before=position(&playing);std::thread::sleep(Duration::from_secs(3));let after=state.lock().unwrap().clone();
        assert_eq!(after.title,playing.title);assert!(position(&after)>before+1.0);
        println!("客户端={} 切歌={} -> {} 暂停/恢复通过，进度={} -> {}，曲长={}",first.source,first.title,next.title,playing.position,after.position,after.duration);
    }

    #[cfg(windows)]
    #[test]
    #[ignore="需要当前系统有提供封面的媒体会话"]
    fn live_current_session_artwork(){
        let _apartment=init_winrt();
        let mut cache=ArtworkCache::default();
        let start=std::time::Instant::now();
        let np=loop {
            let np=query(&mut cache).expect("当前没有媒体会话");
            if np.artwork.is_some(){break np;}
            assert!(start.elapsed()<Duration::from_secs(10),"当前媒体会话没有可读封面");
            std::thread::sleep(Duration::from_millis(100));
        };
        println!("当前媒体：{} / {}；来源 {}；类型 {:?}",np.title,np.artist,np.source,np.kind());
        let cover=np.artwork.expect("当前媒体会话没有可读封面");
        println!("系统封面尺寸：{}×{}",cover.size[0],cover.size[1]);
        if let Ok(path)=std::env::var("DAOZAI_ARTWORK_PROBE") {
            let pixels:Vec<u8>=cover.pixels.iter().flat_map(|p|p.to_srgba_unmultiplied()).collect();
            image::save_buffer(path,&pixels,cover.size[0] as u32,cover.size[1] as u32,image::ColorType::Rgba8).unwrap();
        }
    }
}

#[cfg(all(test,windows))]
mod read_cost {
    use super::*;
    #[test]
    #[ignore="本机实测：每一类读取在真实环境下每轮花多少时间（只读，不改播放状态）"]
    fn live_read_cost_per_poll(){
        let _apartment=init_winrt();
        let mut artwork=ArtworkCache::default();
        let mut netease=netease_playback::Reader::default();let mut bodian=bodian::Reader::default();let mut kuwo=kuwo::Reader::default();
        let mut cost=[std::time::Duration::ZERO;4];let rounds=40;
        let mut last=None;
        for _ in 0..rounds {
            let t=std::time::Instant::now();last=query(&mut artwork);cost[0]+=t.elapsed();
            let t=std::time::Instant::now();let _=netease.poll();cost[1]+=t.elapsed();
            let t=std::time::Instant::now();let _=bodian.poll();cost[2]+=t.elapsed();
            let t=std::time::Instant::now();let _=kuwo.poll();cost[3]+=t.elapsed();
            std::thread::sleep(POLL_FAST);
        }
        let media=last.unwrap_or_default();
        println!("当前：{} · {} 时长{:.1}",media.source,media.title,media.duration);
        for (name,total) in ["系统会话(含酷狗/网易云补全)","网易云日志","波点","酷我"].iter().zip(cost){println!("{name}: 平均 {:?}/轮",total/rounds);}
    }
}
#[cfg(all(test,windows))]
#[test]
#[ignore="本機實測：同時列印系統會話與各播放器本機讀取的結果，以及最終選中的那一路"]
fn live_media_sources(){
    let _apartment=init_winrt();
    let mut artwork=ArtworkCache::default();let mut bodian=bodian::Reader::default();
    for _ in 0..3 {
        let system=query(&mut artwork);let native=bodian.poll();
        let show=|m:&Option<NowPlaying>|m.as_ref().map_or("無".into(),|m|format!("{} · {} - {} ID={:?} 播放{} 類型{:?}",m.source,m.title,m.artist,m.song_id,m.playing,m.playback_type));
        println!("系統會話：{}",show(&system));println!("波點本機：{}",show(&native));
        println!("最終選中：{}",show(&choose_media(system.clone(),native.clone())));
        std::thread::sleep(Duration::from_millis(800));
    }
}
