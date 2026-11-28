//! 介紹片（Intro）專用真實介面片段匯出器。
//!
//! 透過 `daozai-record --intro <out_dir> [clip_name]` 執行，將臺灣在地化版島仔的
//! 真實 egui 介面以 60fps、2x 像素密度、保留透明通道的 RGBA PNG 序列輸出，
//! 供外層動態視覺合成引擎疊加至 1920×1080 影片。

use crate::raster::Raster;
use chrono::{TimeZone, Utc};
use daozai::app::{App, Cmd, Env, Options, FOCUS_PAGE, MAIL_PAGE, MUSIC_PAGE, PW, QUOTA_PAGE, SHELF_PAGE, WEATHER_PAGE, WIN_H, WIN_W};
use daozai::display_layout::ISLAND_HALF_EXTENT;
use daozai::lyrics;
use daozai::mail;
use daozai::model::{Dock, IslandShape, Skin};
use daozai::quota;
use daozai::side_dock::{SIDE_H, SIDE_HALF_EXTENT, SIDE_W};
use daozai::smtc::{MediaKind, NowPlaying, Transport};
use daozai::weather::{Day, Position, Snapshot as WeatherSnapshot, SunTimes};
use eframe::egui::{self, Color32, ColorImage, Event, Pos2, Rect, Shape, Stroke, Vec2};
use std::collections::VecDeque;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;

const PPP: f32 = 2.0;
const FPS: f64 = 60.0;

#[derive(Clone)]
enum Step {
    Move(Pos2, f64),
    Wait(f64),
    Click,
    Press,
    Release,
    DragTo(Pos2, f64),
}

fn ease(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    if x < 0.5 { 4.0 * x * x * x } else { 1.0 - (-2.0 * x + 2.0).powi(3) / 2.0 }
}

/// 生成漸層專輯封面，讓「懸浮雲」皮膚提取真實且豐富的海洋夕陽色調。
fn demo_artwork() -> Arc<ColorImage> {
    let (w, h) = (96usize, 96usize);
    let mut px = Vec::with_capacity(w * h);
    for y in 0..h {
        let v = y as f32 / (h - 1) as f32;
        for x in 0..w {
            let u = x as f32 / (w - 1) as f32;
            let r = (36.0 + 188.0 * u * (1.0 - v * 0.4) + 30.0 * (1.0 - v)).clamp(0.0, 255.0) as u8;
            let g = (76.0 + 112.0 * (1.0 - v) + 60.0 * u * v).clamp(0.0, 255.0) as u8;
            let b = (182.0 + 68.0 * (1.0 - u) + 25.0 * v).clamp(0.0, 255.0) as u8;
            let dx = u - 0.68;
            let dy = v - 0.34;
            let sun = (-(dx * dx + dy * dy) / 0.032).exp();
            let rr = (r as f32 + 120.0 * sun).min(255.0) as u8;
            let gg = (g as f32 + 100.0 * sun).min(255.0) as u8;
            let bb = (b as f32 + 65.0 * sun).min(255.0) as u8;
            px.push(Color32::from_rgb(rr, gg, bb));
        }
    }
    Arc::new(ColorImage { size: [w, h], pixels: px })
}

const DEMO_TITLE: &str = "晚風與海";
const DEMO_ARTIST: &str = "海風樂團";
const DEMO_DUR: f64 = 214.0;
const DEMO_LRC: &str = "\
[00:58.00]把今天折成紙船\n\
[01:02.00]放進晚風裡慢慢走\n\
[01:05.50]海面亮起一盞燈\n\
[01:09.00]像誰在遠處等候\n\
[01:12.50]我們不必急著靠岸\n\
[01:16.00]月光會替我回頭\n\
[01:20.00]把心事交給潮汐\n\
[01:24.00]明天也會溫柔\n";

fn demo_now_playing(pos: f64, playing: bool, art: &Arc<ColorImage>) -> NowPlaying {
    NowPlaying {
        title: DEMO_TITLE.into(),
        artist: DEMO_ARTIST.into(),
        album: String::new(),
        source: String::new(),
        playing,
        position: pos,
        duration: DEMO_DUR,
        artwork: Some(art.clone()),
        playback_type: MediaKind::Music,
        volume: Some((72, false)),
        ..Default::default()
    }
}

fn cursor_shapes(at: Pos2, press: f32) -> Vec<Shape> {
    let s = 1.0 - 0.08 * press;
    let pts: Vec<Pos2> = [(0.0, 0.0), (0.0, 16.5), (3.9, 12.8), (6.6, 19.0), (9.0, 18.0), (6.4, 12.0), (11.6, 12.0)]
        .iter()
        .map(|(x, y)| at + Vec2::new(*x, *y) * s)
        .collect();
    let shadow: Vec<Pos2> = pts.iter().map(|q| *q + Vec2::new(0.8, 1.4)).collect();
    let tris = [(0, 1, 2), (0, 2, 5), (0, 5, 6), (2, 3, 4), (2, 4, 5)];
    let mesh = |pts: &[Pos2], col: Color32| {
        let mut m = egui::Mesh::default();
        for q in pts {
            m.colored_vertex(*q, col);
        }
        for (a, b, c) in tris {
            m.add_triangle(a, b, c);
        }
        Shape::mesh(m)
    };
    vec![
        mesh(&shadow, Color32::from_black_alpha(75)),
        mesh(&pts, Color32::WHITE),
        Shape::closed_line(pts, Stroke::new(1.0_f32, Color32::from_gray(14))),
    ]
}

fn spawn_png_writer(dir: &Path, pw: usize, ph: usize) -> (std::process::Child, std::process::ChildStdin) {
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir).expect("建立輸出目錄失敗");
    let pattern = dir.join("f_%04d.png").to_string_lossy().into_owned();
    let mut child = Command::new("ffmpeg")
        .args([
            "-y", "-loglevel", "error",
            "-f", "rawvideo", "-pix_fmt", "rgba",
            "-s", &format!("{pw}x{ph}"), "-r", "60", "-i", "-",
            "-start_number", "0",
            "-c:v", "png", "-compression_level", "1",
            &pattern,
        ])
        .stdin(Stdio::piped())
        .spawn()
        .expect("需要 ffmpeg");
    let stdin = child.stdin.take().unwrap();
    (child, stdin)
}

fn make_tw_weather_data(now_ts: i64) -> (Vec<Position>, Vec<WeatherSnapshot>) {
    let tz = chrono_tz::Asia::Taipei;
    let local_now = tz.timestamp_opt(now_ts, 0).single().unwrap();
    let date = local_now.date_naive();
    let day_start = tz.from_local_datetime(&date.and_hms_opt(0, 0, 0).unwrap()).earliest().unwrap().timestamp();
    let day_end = tz.from_local_datetime(&date.succ_opt().unwrap().and_hms_opt(0, 0, 0).unwrap()).earliest().unwrap().timestamp();
    let sunrise = tz.from_local_datetime(&date.and_hms_opt(6, 18, 0).unwrap()).earliest().unwrap().timestamp();
    let sunset = tz.from_local_datetime(&date.and_hms_opt(17, 12, 0).unwrap()).earliest().unwrap().timestamp();
    let sun_times = SunTimes { day_start, day_end, sunrise, sunset, timezone: "Asia/Taipei".into() };

    let mk_days = |base_hi: f32, base_lo: f32, codes: [u8; 7], rains: [u32; 7]| -> Vec<Day> {
        let labels = ["今天", "明天", "週一", "週二", "週三", "週四", "週五"];
        let mut out = Vec::new();
        for i in 0..7 {
            let d = date + chrono::Duration::days(i as i64);
            let delta = [0.0, 1.0, -1.0, -2.0, 0.0, 1.0, 2.0][i];
            out.push(Day {
                label: labels[i].into(),
                date: d.format("%Y-%m-%d").to_string(),
                high: base_hi + delta,
                low: base_lo + delta * 0.7,
                code: codes[i],
                rain: rains[i],
            });
        }
        out
    };

    let cities = [
        ("高雄市", 22.6273, 120.3014, 27.0, 28.0, 62, 11.0, 0u8, "晴朗無雲", 29.0, 21.0, [0, 1, 0, 2, 1, 0, 0], [0, 10, 0, 20, 10, 0, 0]),
        ("臺北市", 25.0330, 121.5654, 22.0, 21.0, 74, 15.0, 2u8, "多雲時晴", 24.0, 18.0, [2, 61, 3, 2, 1, 1, 2], [20, 60, 30, 20, 10, 10, 20]),
        ("臺中市", 24.1477, 120.6736, 25.0, 25.0, 65, 10.0, 1u8, "晴間多雲", 27.0, 19.0, [1, 1, 0, 1, 2, 1, 0], [10, 10, 0, 10, 20, 10, 0]),
        ("臺南市", 22.9997, 120.2270, 26.0, 27.0, 64, 12.0, 0u8, "晴朗", 28.0, 20.0, [0, 0, 1, 1, 0, 0, 1], [0, 0, 10, 10, 0, 0, 10]),
        ("花蓮縣", 23.9872, 121.6015, 21.0, 20.0, 82, 18.0, 61u8, "小雨", 23.0, 17.0, [61, 61, 3, 2, 1, 2, 61], [70, 60, 40, 20, 10, 30, 50]),
    ];

    let mut positions = Vec::new();
    let mut snaps = Vec::new();
    for (name, lat, lon, temp, feels, hum, wind, code, desc, hi, lo, codes, rains) in cities {
        let pos = Position { lat, lon, label: name.into(), region: "臺灣".into() };
        positions.push(pos.clone());
        snaps.push(WeatherSnapshot {
            condition: Some(desc.into()),
            attributions: vec!["中央氣象署 CWA".into()],
            place: name.into(),
            position: Some(pos),
            auto: false,
            temp,
            feels: Some(feels),
            humidity: Some(hum),
            wind: Some(wind),
            code,
            day: true,
            high: Some(hi),
            low: Some(lo),
            sunrise: Some("06:18".into()),
            sunset: Some("17:12".into()),
            sun_times: Some(sun_times.clone()),
            days: mk_days(hi, lo, codes, rains),
            at: now_ts,
        });
    }
    (positions, snaps)
}

fn setup_base_dir(tag: &str, extra_settings: &str, with_weather: bool, with_quota: bool, with_mail: bool) -> PathBuf {
    let root = std::env::temp_dir().join(format!("daozai-intro-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let data = root.join("data");
    let files = root.join("files");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::create_dir_all(files.join("專案素材")).unwrap();

    let mk = |name: &str, len: u64| {
        let p = files.join(name);
        let f = std::fs::File::create(&p).unwrap();
        f.set_len(len).unwrap();
        p
    };
    let shelf = [
        mk("企劃簡報.pdf", 2_431_000),
        mk("UI設計稿 v3.png", 1_284_000),
        mk("週報.docx", 48_200),
        files.join("專案素材"),
    ];
    let shelf_body: String = shelf.iter().map(|p| format!("{}\n", p.display())).collect();
    std::fs::write(data.join("shelf.txt"), shelf_body).unwrap();

    let clip_json = serde_json::json!([
        {"pinned": true, "text": "https://github.com/binghao9312/daozai-tw", "at": "14:18"},
        {"pinned": false, "text": "週五 14:30 產品設計評審會議連結", "at": "14:15"},
        {"pinned": false, "text": "cargo build --release --bin daozai", "at": "13:52"},
        {"pinned": false, "text": "高鐵 0652 班次 臺北 → 左營 18:11", "at": "11:40"}
    ]);
    std::fs::write(data.join("clipboard.json"), serde_json::to_vec(&clip_json).unwrap()).unwrap();

    std::fs::write(data.join("todo.txt"), "o|-|回覆設計評審意見\no|-|整理本週版本說明\nx|2026-11-28|測試 LINE 通知喚起\n").unwrap();
    std::fs::write(data.join("water.txt"), "bottle=2000\ngoal=2000\nstart=2026-11-28\n").unwrap();
    let mut hours = [0u32; 24];
    hours[9] = 250;
    hours[11] = 250;
    hours[13] = 250;
    let hs: Vec<String> = hours.iter().map(|h| h.to_string()).collect();
    std::fs::write(data.join("water-extra.txt"), format!("drunk=750\nrefills=0\nremind=1\nhours={}\n", hs.join(","))).unwrap();

    let mut settings = String::from("pet=1\nminimal=0\ngws_onboarded=1\ncalendar_prompt=0\nclipboard_history=1\nshow_weather=1\n");
    if with_weather {
        let now_ts = Utc::now().timestamp();
        let (positions, snaps) = make_tw_weather_data(now_ts);
        std::fs::write(data.join("weather-cities.json"), serde_json::to_vec(&snaps).unwrap()).unwrap();
        settings.push_str("weather_city=高雄市\n");
        settings.push_str(&format!("weather_position={}\n", serde_json::to_string(&Some(&positions[0])).unwrap()));
        settings.push_str(&format!("weather_saved={}\n", serde_json::to_string(&positions).unwrap()));
    }
    if with_quota {
        let qcfg = serde_json::json!({
            "enabled": true,
            "compact": true,
            "selected": "ag-1",
            "colors": {},
            "accounts": [
                {"id": "ag-1", "provider": "Antigravity", "alias": "Antigravity", "source": "agy", "slot": null, "enabled": true, "pinned": true},
                {"id": "cx-1", "provider": "Codex", "alias": "Codex", "source": "codex.json", "slot": null, "enabled": true, "pinned": true},
                {"id": "cl-1", "provider": "Claude", "alias": "Claude", "source": "claude", "slot": "desktop", "enabled": true, "pinned": true},
                {"id": "gm-1", "provider": "Gemini", "alias": "Gemini", "source": "gemini", "slot": "web", "enabled": true, "pinned": false}
            ]
        });
        std::fs::write(data.join("ai-quota.json"), serde_json::to_vec(&qcfg).unwrap()).unwrap();
    }
    if with_mail {
        let mcfg = serde_json::json!([
            {"email": "demo@gmail.com", "provider": "gmail", "enabled": true}
        ]);
        std::fs::write(data.join("mail-accounts.json"), serde_json::to_vec(&mcfg).unwrap()).unwrap();
    }
    settings.push_str(extra_settings);
    std::fs::write(data.join("settings.txt"), settings).unwrap();
    std::env::set_var("DAOZAI_DATA_DIR", &data);
    root
}

fn inject_demo_quota(app: &mut App) {
    let now = Utc::now().timestamp();
    let mk = |id: &str, plan: &str, w1: (&str, i64, f32, i64), w2: (&str, i64, f32, i64), extra: Vec<quota::Window>| {
        quota::Event {
            id: id.into(),
            result: Ok(quota::Snapshot {
                plan: plan.into(),
                at: now,
                windows: vec![
                    quota::Window { label: w1.0.into(), seconds: Some(w1.1), remaining: w1.2, reset: Some(now + w1.3), amount: None },
                    quota::Window { label: w2.0.into(), seconds: Some(w2.1), remaining: w2.2, reset: Some(now + w2.3), amount: None },
                ],
                extra,
                kiro: None,
                wallet: None,
                credits: None,
                relay: None,
                ..Default::default()
            }),
        }
    };
    app.quota_event(mk(
        "ag-1", "Gemini / Claude",
        ("5 小時", 18000, 82.0, 3 * 3600 + 24 * 60),
        ("本週", 604800, 64.0, 4 * 86400),
        vec![quota::Window { label: "Claude / GPT".into(), seconds: Some(18000), remaining: 90.0, reset: Some(now + 4 * 3600), amount: None }],
    ));
    app.quota_event(mk(
        "cx-1", "Plus",
        ("5 小時", 18000, 74.0, 2 * 3600 + 40 * 60),
        ("本週", 604800, 48.0, 3 * 86400),
        vec![],
    ));
    app.quota_event(mk(
        "cl-1", "Pro",
        ("5 小時", 18000, 58.0, 1 * 3600 + 50 * 60),
        ("7 天", 604800, 76.0, 5 * 86400),
        vec![],
    ));
    app.quota_event(mk(
        "gm-1", "AI Pro",
        ("5 小時", 18000, 91.0, 4 * 3600 + 10 * 60),
        ("本週", 604800, 68.0, 4 * 86400),
        vec![],
    ));
}

fn inject_demo_mail(app: &mut App) {
    app.mail_event(mail::Event::Status { account: "demo@gmail.com".into(), status: mail::Status::Ready });
    let prev_notif = app.settings.notifications;
    app.settings.notifications = false;
    let items = [
        (904, "黑貓宅急便", "您的包裹已抵達指定門市", "11:20", None, false, "您的包裹已抵達高雄市左營區博愛門市，請攜帶證件前往領取。"),
        (903, "Apple", "您的 Apple 帳號安全通知", "12:45", None, false, "您剛才在新裝置上登入了 Apple 帳號。"),
        (902, "Google 日曆", "會議邀請：週五產品設計評審", "13:15", None, false, "週五 14:30 產品設計評審會議，請準時參加。"),
        (901, "GitHub", "[GitHub] 請驗證您的裝置", "14:19", Some("482913"), true, "請輸入驗證碼 482913 以完成新裝置登入驗證。"),
    ];
    for (uid, from, subject, time, code, is_new, summary) in items {
        app.mail_event(mail::Event::Mail {
            new: is_new,
            item: mail::Item {
                received_unix: None,
                account: "demo@gmail.com".into(),
                from: from.into(),
                subject: subject.into(),
                time: time.into(),
                code: code.map(str::to_string),
                summary: summary.into(),
                html: String::new().into(),
                links: Vec::new(),
                meeting: None,
                uid,
            },
        });
    }
    app.settings.notifications = prev_notif;
}

struct Runner {
    cw: f32,
    ch: f32,
    ctx: egui::Context,
    app: App,
    ras: Raster,
    rgba: Vec<u8>,
    cursor: Pos2,
    primary_down: bool,
    was_inside: bool,
    region: Rect,
    press_t: f64,
    ripples: Vec<(Pos2, f64)>,
    t: f64,
    show_cursor: bool,
    backdrop: Option<[f32; 3]>,
    glass_blur: bool,
    media: NowPlaying,
    media_start_t: f64,
    media_start_pos: f64,
    screen_mode: bool,
}

impl Runner {
    fn new(cw: f32, ch: f32, app_opts: Options, art: &Arc<ColorImage>, playing: bool, media_pos: f64) -> Self {
        let ctx = egui::Context::default();
        let mut app = App::new(&ctx, app_opts);
        app.set_lyrics(DEMO_TITLE, DEMO_ARTIST, DEMO_DUR, lyrics::parse_lrc(DEMO_LRC));
        let (pw, ph) = ((cw * PPP) as usize, (ch * PPP) as usize);
        Self {
            cw, ch, ctx, app,
            ras: Raster::new(pw, ph),
            rgba: Vec::new(),
            cursor: Pos2::new(cw * 0.85, ch * 0.85),
            primary_down: false,
            was_inside: false,
            region: Rect::NOTHING,
            press_t: -10.0,
            ripples: Vec::new(),
            t: 0.0,
            show_cursor: true,
            backdrop: None,
            glass_blur: false,
            media: demo_now_playing(media_pos, playing, art),
            media_start_t: 0.0,
            media_start_pos: media_pos,
            screen_mode: false,
        }
    }

    fn current_win(&self) -> Rect {
        if self.screen_mode {
            if self.app.settings.dock.is_side() {
                let travel = (self.ch / 2.0 - SIDE_HALF_EXTENT).max(0.0);
                let cy = self.ch / 2.0 + self.app.placement_offset() * travel;
                let x = if self.app.settings.dock == Dock::Left { 0.0 } else { self.cw - SIDE_W };
                Rect::from_min_size(Pos2::new(x, cy - SIDE_H / 2.0), Vec2::new(SIDE_W, SIDE_H))
            } else {
                let travel = (self.cw / 2.0 - ISLAND_HALF_EXTENT).max(0.0);
                let cx = self.cw / 2.0 + self.app.placement_offset() * travel;
                Rect::from_min_size(Pos2::new(cx - WIN_W / 2.0, 0.0), Vec2::new(WIN_W, WIN_H))
            }
        } else {
            Rect::from_min_size(Pos2::new((self.cw - WIN_W) / 2.0, 0.0), Vec2::new(WIN_W, WIN_H))
        }
    }

    fn step_frame(&mut self, extra_events: Vec<Event>, render: bool, pipe: Option<&mut std::process::ChildStdin>) {
        let win = self.current_win();
        let mut events = extra_events;
        let inside = self.region.contains(self.cursor) || self.primary_down;
        if inside {
            events.insert(0, Event::PointerMoved(self.cursor));
        } else if self.was_inside {
            events.insert(0, Event::PointerGone);
        }
        self.was_inside = inside;

        if self.media.playing {
            self.media.position = (self.media_start_pos + (self.t - self.media_start_t)).min(self.media.duration);
        }

        let env = Env {
            t: self.t,
            clock: "14:20".into(),
            today: "2026-11-28".into(),
            date: "11月28日 週六".into(),
            battery: Some(86),
            charging: true,
            network: Some(true),
            cursor: Some(self.cursor),
            idle_seconds: Some(0.0),
            screen_locked: false,
            fullscreen_hidden: false,
            browser_at_top: None,
            media: self.media.clone(),
            volume: Some((72, false)),
            bt: Vec::new(),
            bt_ready: true,
            screen: if self.screen_mode { Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(self.cw, self.ch))) } else { None },
            backdrop: self.backdrop,
            glass_blur: self.glass_blur,
            opaque_surface: false,
            ..Default::default()
        };

        let mut vp = egui::ViewportInfo::default();
        vp.native_pixels_per_point = Some(PPP);
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(self.cw, self.ch))),
            time: Some(self.t),
            predicted_dt: 1.0 / 60.0,
            events,
            focused: true,
            viewports: std::iter::once((egui::ViewportId::ROOT, vp)).collect(),
            ..Default::default()
        };

        let mut fo = None;
        let show_cursor = self.show_cursor;
        let cursor = self.cursor;
        let press_t = self.press_t;
        let t = self.t;
        self.ripples.retain(|(_, t0)| t - t0 < 0.42);
        let ripples_snap = self.ripples.clone();
        let output = self.ctx.run(raw, |ctx| {
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                fo = Some(self.app.frame(ui, win, &env));
            });
            if show_cursor {
                let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Debug, egui::Id::new("intro-cursor")));
                for (at, t0) in &ripples_snap {
                    let k = ((t - t0) / 0.42) as f32;
                    let r = 5.0 + 14.0 * daozai::anim::ease_out_cubic(k);
                    painter.circle_stroke(*at, r, Stroke::new(1.8_f32, Color32::from_white_alpha((175.0 * (1.0 - k)) as u8)));
                }
                let press = (1.0 - ((t - press_t) / 0.16) as f32).clamp(0.0, 1.0);
                painter.extend(cursor_shapes(cursor, press));
            }
        });
        let fo = fo.unwrap();
        self.region = fo.region.translate(win.min.to_vec2());
        for c in fo.cmds {
            if let Cmd::Media(Transport::Toggle) = c {
                self.media.playing = !self.media.playing;
                self.media_start_t = self.t;
                self.media_start_pos = self.media.position;
            }
        }
        self.ras.update_textures(&output.textures_delta);
        if render {
            let prims = self.ctx.tessellate(output.shapes, output.pixels_per_point);
            self.ras.buf.fill([0.0, 0.0, 0.0, 0.0]);
            self.ras.draw(&prims, output.pixels_per_point);
            self.ras.to_rgba8_alpha(&mut self.rgba);
            if let Some(p) = pipe {
                let _ = p.write_all(&self.rgba);
            }
        }
        self.ras.free_textures(&output.textures_delta);
        self.t += 1.0 / FPS;
    }

    fn run_script(&mut self, steps: Vec<Step>, render: bool, mut pipe: Option<&mut std::process::ChildStdin>, mut on_tick: impl FnMut(&mut Self, usize)) {
        let mut queue: VecDeque<Step> = steps.into();
        let mut cur: Option<(Step, f64, Pos2)> = None;
        let mut pending_release_at: Option<f64> = None;
        let mut frame_idx = 0usize;

        loop {
            let mut extra = Vec::new();
            let mut done = false;
            loop {
                if cur.is_none() {
                    match queue.pop_front() {
                        Some(s) => cur = Some((s, self.t, self.cursor)),
                        None => { done = true; break; }
                    }
                }
                let (s, t0, from) = cur.clone().unwrap();
                match s {
                    Step::Move(to, d) => {
                        let k = if d <= 0.0 { 1.0 } else { ease((self.t - t0) / d) };
                        self.cursor = from + (to - from) * k as f32;
                        let arc = (k * std::f64::consts::PI).sin() as f32 * (to - from).length() * 0.03;
                        self.cursor.y -= arc;
                        if k >= 1.0 { self.cursor = to; cur = None; continue; }
                    }
                    Step::DragTo(to, d) => {
                        let k = if d <= 0.0 { 1.0 } else { ease((self.t - t0) / d) };
                        self.cursor = from + (to - from) * k as f32;
                        if k >= 1.0 { self.cursor = to; cur = None; continue; }
                    }
                    Step::Wait(d) => {
                        if self.t - t0 >= d { cur = None; continue; }
                    }
                    Step::Click => {
                        if self.t == t0 {
                            extra.push(Event::PointerButton { pos: self.cursor, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() });
                            self.press_t = self.t;
                            self.ripples.push((self.cursor, self.t));
                            pending_release_at = Some(self.t + 0.08);
                        }
                        if self.t - t0 >= 0.12 {
                            cur = None;
                            continue;
                        }
                    }
                    Step::Press => {
                        extra.push(Event::PointerButton { pos: self.cursor, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() });
                        self.press_t = self.t;
                        self.primary_down = true;
                        self.ripples.push((self.cursor, self.t));
                        cur = None;
                    }
                    Step::Release => {
                        extra.push(Event::PointerButton { pos: self.cursor, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() });
                        self.primary_down = false;
                        cur = None;
                    }
                }
                break;
            }
            if done { break; }
            if let Some(rel) = pending_release_at {
                if self.t >= rel {
                    extra.push(Event::PointerButton { pos: self.cursor, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() });
                    pending_release_at = None;
                }
            }
            on_tick(self, frame_idx);
            self.step_frame(extra, render, pipe.as_deref_mut());
            frame_idx += 1;
        }
    }
}

fn p_top(cw: f32, x: f32, y: f32) -> Pos2 {
    Pos2::new(cw / 2.0 - PW / 2.0 + x, y)
}

fn warmup_open(r: &mut Runner, page: usize, frames: usize) {
    r.cursor = p_top(r.cw, 210.0, 68.0);
    r.app.show_page(page);
    for _ in 0..frames {
        r.step_frame(vec![], false, None);
    }
}

pub fn run(out_dir: &str, filter: Option<&str>) {
    let out = PathBuf::from(out_dir);
    std::fs::create_dir_all(&out).unwrap();
    let art = demo_artwork();
    let want = |name: &str| filter.map_or(true, |f| f == name);

    // 1. 置物架 + 剪貼簿 (2.2s)
    if want("shelf") {
        eprintln!("[intro] rendering shelf...");
        let root = setup_base_dir("shelf", "", false, false, false);
        let mut r = Runner::new(640.0, 190.0, Options { fetch_lyrics: false, pet_idle: 45.0 }, &art, false, 60.0);
        warmup_open(&mut r, SHELF_PAGE, 45);
        r.cursor = p_top(640.0, 210.0, 126.0);
        let (mut ff, mut pipe) = spawn_png_writer(&out.join("shelf"), 1280, 380);
        r.run_script(vec![
            Step::Wait(0.45),
            Step::Move(p_top(640.0, 88.0, 19.5), 0.45),
            Step::Click,
            Step::Move(p_top(640.0, 210.0, 74.0), 0.45),
            Step::Wait(0.75),
        ], true, Some(&mut pipe), |_, _| {});
        drop(pipe); let _ = ff.wait(); let _ = std::fs::remove_dir_all(root);
    }

    // 2. 信箱與驗證碼 (2.2s)
    if want("mail") {
        eprintln!("[intro] rendering mail...");
        let root = setup_base_dir("mail", "", false, false, true);
        let mut r = Runner::new(640.0, 200.0, Options { fetch_lyrics: false, pet_idle: 45.0 }, &art, false, 60.0);
        inject_demo_mail(&mut r.app);
        warmup_open(&mut r, MAIL_PAGE, 45);
        r.cursor = p_top(640.0, 210.0, 128.0);
        let (mut ff, mut pipe) = spawn_png_writer(&out.join("mail"), 1280, 400);
        r.run_script(vec![
            Step::Wait(0.25),
            Step::Move(p_top(640.0, 96.0, 74.0), 0.45),
            Step::Wait(0.10),
            Step::Click,
            Step::Wait(1.25),
        ], true, Some(&mut pipe), |_, _| {});
        drop(pipe); let _ = ff.wait(); let _ = std::fs::remove_dir_all(root);
    }

    // 3. 專注與健康飲水 (2.2s)
    if want("daily") {
        eprintln!("[intro] rendering daily...");
        let root = setup_base_dir("daily", "", false, false, false);
        let mut r = Runner::new(640.0, 190.0, Options { fetch_lyrics: false, pet_idle: 45.0 }, &art, false, 60.0);
        warmup_open(&mut r, FOCUS_PAGE, 45);
        r.cursor = p_top(640.0, 267.0, 106.0);
        let (mut ff, mut pipe) = spawn_png_writer(&out.join("daily"), 1280, 380);
        r.run_script(vec![
            Step::Wait(0.12),
            Step::Click, // 開始專注
            Step::Wait(0.32),
            Step::Move(p_top(640.0, 398.0, 68.0), 0.28),
            Step::Click, // 切到健康飲水頁
            Step::Move(p_top(640.0, 74.0, 110.5), 0.36),
            Step::Click, // +250ml 水波上升
            Step::Wait(0.85),
        ], true, Some(&mut pipe), |_, _| {});
        drop(pipe); let _ = ff.wait(); let _ = std::fs::remove_dir_all(root);
    }

    // 4. 島上單行歌詞 (4.4s，供核心功能與音樂段落共用)
    if want("lyrics") {
        eprintln!("[intro] rendering lyrics...");
        let root = setup_base_dir("lyrics", "island_lyrics=1\n", false, false, false);
        let mut r = Runner::new(640.0, 90.0, Options { fetch_lyrics: false, pet_idle: 45.0 }, &art, true, 59.0);
        r.show_cursor = false;
        r.cursor = Pos2::new(600.0, 80.0);
        for _ in 0..35 { r.step_frame(vec![], false, None); }
        let (mut ff, mut pipe) = spawn_png_writer(&out.join("lyrics"), 1280, 180);
        r.run_script(vec![Step::Wait(4.4)], true, Some(&mut pipe), |_, _| {});
        drop(pipe); let _ = ff.wait(); let _ = std::fs::remove_dir_all(root);
    }

    // 5. 訊息上島：LINE 橫幅 → Discord 橫幅 → 展開未讀側邊列 (4.2s)
    if want("messages") {
        eprintln!("[intro] rendering messages...");
        let root = setup_base_dir("messages", "read_notifications=1\nwechat_notifications=1\nline_notifications=1\nnotification_preview=0\n", true, false, false);
        let mut r = Runner::new(820.0, 190.0, Options { fetch_lyrics: false, pet_idle: 45.0 }, &art, false, 60.0);
        r.cursor = Pos2::new(660.0, 165.0);
        for _ in 0..40 { r.step_frame(vec![], false, None); }
        let (mut ff, mut pipe) = spawn_png_writer(&out.join("messages"), 1640, 380);
        // 第 1 段：收起態等待 0.25s → LINE 通知彈出，展示 1.25s
        r.run_script(vec![Step::Wait(1.50)], true, Some(&mut pipe), |runner, fi| {
            if fi == 15 {
                runner.app.receive_notification("LINE".into(), "LINE.LINE".into(), "今晚 7 點聚餐別忘了！".into());
            }
        });
        // 靜默快轉讓 LINE 橫幅自然收起，但保留未讀徽章
        for _ in 0..215 { r.step_frame(vec![], false, None); }
        // 第 2 段：Discord 通知彈出，同時右側展示 LINE + Discord 雙未讀圖示 (1.35s)
        r.app.receive_notification("Discord".into(), "Discord".into(), "#dev-general 有新訊息".into());
        r.run_script(vec![Step::Wait(1.35)], true, Some(&mut pipe), |_, _| {});
        // 靜默快轉讓 Discord 橫幅自然收起，保留雙未讀圖示於常駐藥丸
        for _ in 0..215 { r.step_frame(vec![], false, None); }
        // 第 3 段：游標移上常駐藥丸，展開島體與右側 LINE + Discord 未讀側欄 (1.35s)
        r.run_script(vec![
            Step::Wait(0.18),
            Step::Move(Pos2::new(410.0, 16.0), 0.35),
            Step::Wait(0.82),
        ], true, Some(&mut pipe), |_, _| {});
        drop(pipe); let _ = ff.wait(); let _ = std::fs::remove_dir_all(root);
    }

    // 6. 5 款皮膚 × 2 種形態 (6.4s)
    if want("skins") {
        eprintln!("[intro] rendering skins...");
        let root = setup_base_dir("skins", "island_lyrics=1\n", false, false, false);
        let mut r = Runner::new(640.0, 190.0, Options { fetch_lyrics: false, pet_idle: 45.0 }, &art, true, 60.5);
        r.show_cursor = false;
        warmup_open(&mut r, MUSIC_PAGE, 45);
        let (mut ff, mut pipe) = spawn_png_writer(&out.join("skins"), 1280, 380);
        // 每約 0.90s 切換一款組合，共 7 組（經典、奶油、毛玻璃淺、毛玻璃深、懸浮雲、奶油膠囊、毛玻璃膠囊）
        r.run_script(vec![
            Step::Move(p_top(640.0, 120.0, 82.0), 3.60),
            Step::Move(p_top(640.0, 320.0, 62.0), 1.00), // 懸浮雲期間光暈跟隨
            Step::Move(p_top(640.0, 210.0, 74.0), 1.80),
        ], true, Some(&mut pipe), |runner, fi| {
            let sec = fi as f64 / FPS;
            let (skin, shape, bg, blur) = if sec < 0.90 {
                (Skin::Classic, IslandShape::Notch, None, false)
            } else if sec < 1.80 {
                (Skin::Cream, IslandShape::Notch, None, false)
            } else if sec < 2.75 {
                (Skin::GlassLight, IslandShape::Notch, Some([0.66, 0.69, 0.97]), true)
            } else if sec < 3.70 {
                (Skin::GlassDark, IslandShape::Notch, Some([0.10, 0.14, 0.23]), true)
            } else if sec < 4.65 {
                (Skin::Fluid, IslandShape::Notch, None, false)
            } else if sec < 5.55 {
                (Skin::Cream, IslandShape::Pill, None, false)
            } else {
                (Skin::GlassDark, IslandShape::Pill, Some([0.65, 0.68, 0.97]), true)
            };
            runner.app.settings.skin = skin;
            runner.app.settings.island_shape = shape;
            runner.backdrop = bg;
            runner.glass_blur = blur;
        });
        drop(pipe); let _ = ff.wait(); let _ = std::fs::remove_dir_all(root);
    }

    // 7. 拖到哪，停到哪（完整 960×540 邏輯畫布 → 1920×1080 透明疊加）(4.2s)
    if want("dock") {
        eprintln!("[intro] rendering dock...");
        let root = setup_base_dir("dock", "island_lyrics=1\n", true, false, false);
        let mut r = Runner::new(960.0, 540.0, Options { fetch_lyrics: false, pet_idle: 45.0 }, &art, true, 62.0);
        r.screen_mode = true;
        r.cursor = Pos2::new(480.0, 72.0);
        r.app.show_page(MUSIC_PAGE);
        for _ in 0..45 { r.step_frame(vec![], false, None); }
        let (mut ff, mut pipe) = spawn_png_writer(&out.join("dock"), 1920, 1080);
        r.run_script(vec![
            Step::Move(Pos2::new(480.0, 17.0), 0.35),
            Step::Press,
            Step::Wait(0.18),
            Step::DragTo(Pos2::new(665.0, 17.0), 0.55), // 往右拉開
            Step::DragTo(Pos2::new(480.0, 17.0), 0.55), // 拉回正中觸發綠色磁吸掃光！
            Step::Wait(0.45),
            Step::DragTo(Pos2::new(26.0, 235.0), 0.90), // 拉向左側邊緣變直條！
            Step::Release,
            Step::Move(Pos2::new(115.0, 245.0), 0.35),
            Step::Wait(0.87),
        ], true, Some(&mut pipe), |_, _| {});
        drop(pipe); let _ = ff.wait(); let _ = std::fs::remove_dir_all(root);
    }

    // 8. 臺灣天氣（5 城下拉切換 + 日出日落弧線）(3.8s)
    if want("weather") {
        eprintln!("[intro] rendering weather...");
        let root = setup_base_dir("weather", "", true, false, false);
        let mut r = Runner::new(640.0, 260.0, Options { fetch_lyrics: false, pet_idle: 45.0 }, &art, false, 60.0);
        warmup_open(&mut r, WEATHER_PAGE, 50);
        r.cursor = p_top(640.0, 195.0, 80.0);
        let (mut ff, mut pipe) = spawn_png_writer(&out.join("weather"), 1280, 520);
        // 城市下拉：y = 232 - 10 - (6*27 + 27 + 10) = 34.0；第 5 列（花蓮縣，index=5）ry = 39 + 5*27 = 174 -> 中心 187
        r.run_script(vec![
            Step::Wait(0.45),
            Step::Move(p_top(640.0, 124.0, 112.0), 0.35),
            Step::Click, // 打開 5 城下拉清單
            Step::Wait(0.35),
            Step::Move(p_top(640.0, 170.0, 187.0), 0.45),
            Step::Click, // 切換至花蓮縣
            Step::Wait(0.55),
            Step::Move(p_top(640.0, 342.0, 94.0), 0.35),
            Step::Click, // 點開日出日落
            Step::Wait(1.30),
        ], true, Some(&mut pipe), |_, _| {});
        drop(pipe); let _ = ff.wait(); let _ = std::fs::remove_dir_all(root);
    }

    // 9. AI Usage（Antigravity / Codex / Claude / Gemini 切換）(4.0s)
    if want("quota") {
        eprintln!("[intro] rendering quota...");
        let root = setup_base_dir("quota", "", false, true, false);
        let mut r = Runner::new(640.0, 190.0, Options { fetch_lyrics: false, pet_idle: 45.0 }, &art, false, 60.0);
        inject_demo_quota(&mut r.app);
        warmup_open(&mut r, QUOTA_PAGE, 45);
        r.cursor = p_top(640.0, 106.0, 40.5);
        let (mut ff, mut pipe) = spawn_png_writer(&out.join("quota"), 1280, 380);
        r.run_script(vec![
            Step::Wait(0.85),
            Step::Move(p_top(640.0, 205.0, 40.5), 0.25),
            Step::Click, // Codex
            Step::Wait(0.75),
            Step::Move(p_top(640.0, 304.0, 40.5), 0.25),
            Step::Click, // Claude
            Step::Wait(0.75),
            Step::Move(p_top(640.0, 357.0, 40.5), 0.22),
            Step::Click, // › 切到 Gemini
            Step::Wait(0.93),
        ], true, Some(&mut pipe), |_, _| {});
        drop(pipe); let _ = ff.wait(); let _ = std::fs::remove_dir_all(root);
    }

    eprintln!("[intro] all requested clips done -> {}", out.display());
}
