#![windows_subsystem = "windows"]
// Kinetic Lyrics 音频来源助手（Windows SMTC -> 本地 HTTP 127.0.0.1:39765）
// 向壁纸提供各媒体应用的会话、播放状态、进度、封面，并标明来源应用（AM-Light/网易云/Edge 等）。
use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::c_void;
use std::fmt::Write as FmtWrite;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::windows::process::CommandExt;
use std::process::Command;
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use windows::core::{w, PCWSTR, PWSTR};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSessionManager as SessionManager,
    GlobalSystemMediaTransportControlsSessionMediaProperties as MediaProperties,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as PlaybackStatus,
};
use windows::Storage::Streams::DataReader;
use windows::Win32::Media::Audio::{
    eConsole, eRender, IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator, MMDeviceEnumerator,
    AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, WAVEFORMATEX,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED,
};
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders,
    WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetOption, WinHttpSetTimeouts,
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_ACCESS_TYPE_NO_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_OPEN_REQUEST_FLAGS,
    WINHTTP_OPTION_REDIRECT_POLICY, WINHTTP_OPTION_REDIRECT_POLICY_ALWAYS, WINHTTP_QUERY_FLAG_NUMBER,
    WINHTTP_QUERY_STATUS_CODE,
};
use windows::Win32::UI::Controls::Dialogs::{
    CommDlgExtendedError, GetOpenFileNameW, OPENFILENAMEW, OFN_EXPLORER, OFN_FILEMUSTEXIST,
    OFN_HIDEREADONLY, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST,
};
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

const PORT: u16 = 39765;
const POLL_MS: u64 = 700;
const MAX_THUMB: u64 = 16 * 1024 * 1024;
const VERSION: &str = "0.5.0";
const FFT_N: usize = 2048;

#[derive(Clone)]
struct SessionData {
    id: String,
    friendly: String,
    title: String,
    artist: String,
    album: String,
    album_artist: String,
    status: String,
    thumb: String,
    playing: bool,
    browser: bool,
    local: bool,
    current: bool,
    position: f64,
    duration: f64,
    changed: i64,
    index: i32,
}

struct ThumbData {
    bytes: Vec<u8>,
    mime: &'static str,
    version: i32,
}

#[derive(Clone)]
struct Snapshot {
    ok: bool,
    ts: i64,
    sessions: Vec<SessionData>,
    thumbs: HashMap<String, Arc<ThumbData>>,
    // 最近若干版本封面，key = "app\nversion"，避免歌曲切换瞬间旧 URL 请求落到 404
    thumbs_ver: HashMap<String, Arc<ThumbData>>,
}

impl Snapshot {
    fn empty() -> Self {
        Self { ok: false, ts: now_ms(), sessions: Vec::new(), thumbs: HashMap::new(), thumbs_ver: HashMap::new() }
    }
}

struct PollCache {
    last_sig: HashMap<String, String>,
    changed_at: HashMap<String, i64>,
    thumb_key: HashMap<String, String>,
    thumb_retry: HashMap<String, (String, Instant)>,
    thumbs: HashMap<String, Arc<ThumbData>>,
    thumbs_ver: HashMap<String, Arc<ThumbData>>,
    thumb_hist_order: VecDeque<String>,
    thumb_version: i32,
}

impl PollCache {
    fn new() -> Self {
        Self {
            last_sig: HashMap::new(),
            changed_at: HashMap::new(),
            thumb_key: HashMap::new(),
            thumb_retry: HashMap::new(),
            thumbs: HashMap::new(),
            thumbs_ver: HashMap::new(),
            thumb_hist_order: VecDeque::new(),
            thumb_version: 0,
        }
    }
}

fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

fn friendly(id: &str) -> String {
    let l = id.to_ascii_lowercase();
    if l.contains("msedge") { return "Microsoft Edge".into(); }
    if l.contains("am-light") { return "AM-Light 本地音乐".into(); }
    if l.contains("cloudmusic") || l.contains("netease") { return "网易云音乐".into(); }
    if l.contains("qqmusic") { return "QQ音乐".into(); }
    if l.contains("kugou") { return "酷狗音乐".into(); }
    if l.contains("kuwo") { return "酷我音乐".into(); }
    if l.contains("spotify") { return "Spotify".into(); }
    if l.contains("foobar") { return "foobar2000".into(); }
    if l.contains("musicbee") { return "MusicBee".into(); }
    if l.contains("aimp") { return "AIMP".into(); }
    if l.contains("potplayer") { return "PotPlayer".into(); }
    if l.contains("vlc") { return "VLC".into(); }
    if l.contains("chrome") { return "Google Chrome".into(); }
    if l.contains("firefox") { return "Mozilla Firefox".into(); }
    if l.contains("brave") { return "Brave".into(); }
    if l.contains("opera") { return "Opera".into(); }
    if l.contains("vivaldi") { return "Vivaldi".into(); }
    if let Some(stem) = id.strip_suffix(".exe").or_else(|| id.strip_suffix(".EXE")) {
        return stem.to_string();
    }
    if let Some(dot) = id.rfind('.') {
        if dot > 0 { return id[..dot].to_string(); }
    }
    if id.is_empty() { "未知应用".into() } else { id.to_string() }
}

fn is_browser(id: &str) -> bool {
    let l = id.to_ascii_lowercase();
    ["msedge", "microsoftedge", "chrome", "firefox", "brave", "opera", "vivaldi", "iexplore", "browser", "thorium", "yandex", "safari"]
        .iter()
        .any(|k| l.contains(k))
}

fn is_system_media(id: &str) -> bool {
    let l = id.to_ascii_lowercase();
    ["wallpaper", "steamwebhelper", "explorer", "searchapp", "shellexperience"]
        .iter()
        .any(|k| l.contains(k))
}

fn detect_mime(b: &[u8]) -> &'static str {
    if b.len() >= 4 && b[0] == 0x89 && b[1] == 0x50 && b[2] == 0x4E && b[3] == 0x47 {
        "image/png"
    } else if b.len() >= 3 && b[0] == 0xFF && b[1] == 0xD8 && b[2] == 0xFF {
        "image/jpeg"
    } else if b.len() >= 4 && b[0] == 0x47 && b[1] == 0x49 && b[2] == 0x46 {
        "image/gif"
    } else if b.len() >= 12 && &b[..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        "image/webp"
    } else {
        "image/jpeg"
    }
}

fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.' || b == b'~' {
            out.push(b as char);
        } else {
            let _ = write!(out, "%{:02X}", b);
        }
    }
    out
}

fn percent_decode(s: &str) -> String {
    fn hex(b: u8) -> Option<u8> {
        match b {
            b'0'..=b'9' => Some(b - b'0'),
            b'a'..=b'f' => Some(b - b'a' + 10),
            b'A'..=b'F' => Some(b - b'A' + 10),
            _ => None,
        }
    }
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => { out.push(b' '); i += 1; }
            b'%' if i + 2 < b.len() => {
                if let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2])) {
                    out.push(h * 16 + l);
                    i += 3;
                } else {
                    out.push(b[i]);
                    i += 1;
                }
            }
            x => { out.push(x); i += 1; }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn query_param(query: &str, name: &str) -> String {
    for kv in query.split('&') {
        let mut it = kv.splitn(2, '=');
        let k = it.next().unwrap_or("");
        let v = it.next().unwrap_or("");
        if percent_decode(k) == name {
            return percent_decode(v);
        }
    }
    String::new()
}

fn update_thumb(id: &str, props: &MediaProperties, title: &str, artist: &str, album: &str, cache: &mut PollCache) {
    let key = format!("{}\n{}\n{}", title, artist, album);
    let cached_key = cache.thumb_key.get(id);
    let same_key = cached_key.map(|s| s == &key).unwrap_or(false);
    // 已有该曲目的封面缓存：无需重复读取
    if same_key && cache.thumbs.contains_key(id) {
        return;
    }
    // 换歌后旧封面立即视为无效（旧版本仍保留在 thumbs_ver 中供在途请求取用）
    if !same_key {
        cache.thumbs.remove(id);
    }
    // 本曲封面读取失败时不记为成功，约 900ms 后自动重试
    if let Some((k, at)) = cache.thumb_retry.get(id) {
        if k == &key && at.elapsed() < Duration::from_millis(900) {
            return;
        }
    }
    cache.thumb_retry.insert(id.to_string(), (key.clone(), Instant::now()));
    let bytes = props.Thumbnail().ok().and_then(|thumb| {
        let stream = thumb.OpenReadAsync().ok()?.get().ok()?;
        let size = stream.Size().ok()?;
        if size == 0 || size > MAX_THUMB {
            return None;
        }
        let input = stream.GetInputStreamAt(0).ok()?;
        let reader = DataReader::CreateDataReader(&input).ok()?;
        let loaded = reader.LoadAsync(size as u32).ok()?.get().ok()? as usize;
        let mut buf = vec![0u8; loaded.min(size as usize)];
        if buf.is_empty() || reader.ReadBytes(&mut buf).is_err() {
            let _ = reader.Close();
            return None;
        }
        let _ = reader.Close();
        Some(buf)
    });
    match bytes {
        Some(b) if !b.is_empty() => {
            cache.thumb_key.insert(id.to_string(), key);
            cache.thumb_retry.remove(id);
            cache.thumb_version = cache.thumb_version.wrapping_add(1);
            let mime = detect_mime(&b);
            let td = Arc::new(ThumbData { bytes: b, mime, version: cache.thumb_version });
            cache.thumbs.insert(id.to_string(), td.clone());
            let hk = format!("{}\n{}", id, cache.thumb_version);
            cache.thumbs_ver.insert(hk.clone(), td);
            cache.thumb_hist_order.push_back(hk);
            while cache.thumb_hist_order.len() > 16 {
                if let Some(old) = cache.thumb_hist_order.pop_front() {
                    cache.thumbs_ver.remove(&old);
                }
            }
        }
        _ => {
            // 读取失败/封面尚未就绪：清除成功标记，下次轮询继续重试
            cache.thumb_key.remove(id);
            cache.thumbs.remove(id);
        }
    }
}

fn poll_once(mgr: &mut Option<SessionManager>, cache: &mut PollCache) -> Option<Snapshot> {
    if mgr.is_none() {
        *mgr = SessionManager::RequestAsync().ok().and_then(|op| op.get().ok());
    }
    let m = mgr.as_ref()?;
    let current_id = m
        .GetCurrentSession()
        .ok()
        .and_then(|s| s.SourceAppUserModelId().ok())
        .map(|h| h.to_string())
        .unwrap_or_default();
    let sessions = match m.GetSessions() {
        Ok(v) => v,
        Err(_) => { *mgr = None; return None; }
    };
    let now = now_ms();
    let mut list: Vec<SessionData> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut index = 0i32;

    for s in &sessions {
        let id = match s.SourceAppUserModelId().ok().map(|h| h.to_string()) {
            Some(v) if !v.is_empty() => v,
            _ => continue,
        };
        if !seen.insert(id.clone()) {
            continue;
        }
        let browser = is_browser(&id);
        let mut d = SessionData {
            id: id.clone(),
            friendly: friendly(&id),
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            album_artist: String::new(),
            status: "stopped".into(),
            thumb: String::new(),
            playing: false,
            browser,
            local: !browser && !is_system_media(&id),
            current: id == current_id,
            position: 0.0,
            duration: 0.0,
            changed: now,
            index,
        };
        index += 1;

        if let Ok(props) = s.TryGetMediaPropertiesAsync().and_then(|op| op.get()) {
            d.title = props.Title().map(|h| h.to_string()).unwrap_or_default();
            d.artist = props.Artist().map(|h| h.to_string()).unwrap_or_default();
            d.album = props.AlbumTitle().map(|h| h.to_string()).unwrap_or_default();
            d.album_artist = props.AlbumArtist().map(|h| h.to_string()).unwrap_or_default();
            update_thumb(&id, &props, &d.title, &d.artist, &d.album, cache);
        }

        if let Ok(pb) = s.GetPlaybackInfo().and_then(|pb| pb.PlaybackStatus()) {
            if pb == PlaybackStatus::Playing {
                d.status = "playing".into();
                d.playing = true;
            } else if pb == PlaybackStatus::Paused {
                d.status = "paused".into();
            }
        }

        if let Ok(tl) = s.GetTimelineProperties() {
            let pos = tl.Position().map(|t| t.Duration as f64 / 10_000_000.0).unwrap_or(0.0);
            let start = tl.StartTime().map(|t| t.Duration as f64 / 10_000_000.0).unwrap_or(0.0);
            let end = tl.EndTime().map(|t| t.Duration as f64 / 10_000_000.0).unwrap_or(0.0);
            d.position = if pos.is_finite() && pos > 0.0 { pos } else { 0.0 };
            let dur = end - start;
            d.duration = if dur.is_finite() && dur > 0.0 { dur } else if end.is_finite() && end > 0.0 { end } else { 0.0 };
        }

        let sig = format!("{}\n{}\n{}\n{}", d.title, d.artist, d.album, d.status);
        let changed = if cache.last_sig.get(&id).map(|s| s == &sig).unwrap_or(false) {
            *cache.changed_at.get(&id).unwrap_or(&now)
        } else {
            cache.last_sig.insert(id.clone(), sig);
            cache.changed_at.insert(id.clone(), now);
            now
        };
        d.changed = changed;
        if let Some(td) = cache.thumbs.get(&id) {
            d.thumb = format!("/thumb?app={}&v={}", url_encode(&id), td.version);
        }
        list.push(d);
    }

    Some(Snapshot { ok: true, ts: now, sessions: list, thumbs: cache.thumbs.clone(), thumbs_ver: cache.thumbs_ver.clone() })
}

fn json_str(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => { let _ = write!(out, "\\u{:04x}", c as u32); }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn state_json(snap: &Snapshot) -> String {
    let mut out = String::with_capacity(512 + snap.sessions.len() * 256);
    let _ = write!(out, "{{\"ok\":{},\"ts\":{},\"version\":\"{}\",\"proxy\":true,\"sessions\":[", if snap.ok { "true" } else { "false" }, snap.ts, VERSION);
    for (i, s) in snap.sessions.iter().enumerate() {
        if i > 0 { out.push(','); }
        out.push_str("{\"id\":"); json_str(&s.id, &mut out);
        out.push_str(",\"friendly\":"); json_str(&s.friendly, &mut out);
        out.push_str(",\"title\":"); json_str(&s.title, &mut out);
        out.push_str(",\"artist\":"); json_str(&s.artist, &mut out);
        out.push_str(",\"album\":"); json_str(&s.album, &mut out);
        out.push_str(",\"albumArtist\":"); json_str(&s.album_artist, &mut out);
        out.push_str(",\"status\":"); json_str(&s.status, &mut out);
        let _ = write!(out, ",\"playing\":{}", if s.playing { "true" } else { "false" });
        let _ = write!(out, ",\"browser\":{}", if s.browser { "true" } else { "false" });
        let _ = write!(out, ",\"local\":{}", if s.local { "true" } else { "false" });
        let _ = write!(out, ",\"current\":{}", if s.current { "true" } else { "false" });
        let _ = write!(out, ",\"position\":{:.3}", if s.position.is_finite() { s.position } else { 0.0 });
        let _ = write!(out, ",\"duration\":{:.3}", if s.duration.is_finite() { s.duration } else { 0.0 });
        let _ = write!(out, ",\"changed\":{},\"index\":{},\"thumb\":", s.changed, s.index);
        json_str(&s.thumb, &mut out);
        out.push('}');
    }
    out.push_str("]}");
    out
}

// ---------- 系统音频回环频谱（Edge 浏览器独立运行时代替 Wallpaper Engine 的音频监听） ----------
#[derive(Clone)]
struct AudioSnap {
    ok: bool,
    ts_ms: i64,
    frame: [u8; 128],
}
impl AudioSnap {
    fn new() -> Self { Self { ok: false, ts_ms: now_ms(), frame: [0u8; 128] } }
}

struct SpecProc { re: Vec<f32>, im: Vec<f32>, mag: Vec<f32> }
impl SpecProc {
    fn new() -> Self { Self { re: vec![0.0; FFT_N], im: vec![0.0; FFT_N], mag: vec![0.0; FFT_N / 2 + 1] } }
}

fn push_sample(ring: &mut VecDeque<f32>, v: f32) {
    if ring.len() >= FFT_N { ring.pop_front(); }
    ring.push_back(if v.is_finite() { v.clamp(-1.0, 1.0) } else { 0.0 });
}

fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 { j ^= bit; bit >>= 1; }
        j ^= bit;
        if i < j { re.swap(i, j); im.swap(i, j); }
    }
    let mut len = 2usize;
    while len <= n {
        let ang = -2.0f32 * std::f32::consts::PI / len as f32;
        let wr = ang.cos();
        let wi = ang.sin();
        for i in (0..n).step_by(len) {
            let mut cr = 1.0f32;
            let mut ci = 0.0f32;
            for k in 0..len / 2 {
                let ur = re[i + k];
                let ui = im[i + k];
                let xr = re[i + k + len / 2];
                let xi = im[i + k + len / 2];
                let vr = xr * cr - xi * ci;
                let vi = xr * ci + xi * cr;
                re[i + k] = ur + vr;
                im[i + k] = ui + vi;
                re[i + k + len / 2] = ur - vr;
                im[i + k + len / 2] = ui - vi;
                let ncr = cr * wr - ci * wi;
                ci = cr * wi + ci * wr;
                cr = ncr;
            }
        }
        len <<= 1;
    }
}

fn compute_spectrum(proc: &mut SpecProc, ring: &VecDeque<f32>, rate: u32) -> [u8; 128] {
    let n = FFT_N;
    for v in proc.re.iter_mut() { *v = 0.0; }
    for v in proc.im.iter_mut() { *v = 0.0; }
    let take = ring.len().min(n);
    if take >= 32 {
        let start = ring.len() - take;
        let off = n - take;
        let denom = (take - 1) as f32;
        for (i, &v) in ring.iter().skip(start).enumerate() {
            let w = 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / denom).cos();
            proc.re[off + i] = v * w;
        }
    }
    fft(&mut proc.re, &mut proc.im);
    let bins = n / 2;
    let scale = 4.0 / n as f32;
    for k in 0..=bins {
        let r = proc.re[k];
        let i = proc.im[k];
        proc.mag[k] = (r * r + i * i).sqrt() * scale;
    }
    let sr = (rate.max(8000)) as f32;
    let fmin = 30.0f32;
    let fmax = (sr * 0.48).min(16000.0).max(4000.0);
    let mut out = [0u8; 128];
    if take < 32 { return out; }
    for b in 0..64usize {
        let lo = fmin * (fmax / fmin).powf(b as f32 / 64.0);
        let hi = fmin * (fmax / fmin).powf((b + 1) as f32 / 64.0);
        let klo = ((lo / sr * n as f32).floor() as usize).max(1);
        let khi = ((hi / sr * n as f32).ceil() as usize).clamp(klo, bins);
        let mut peak = 0.0f32;
        let mut sum = 0.0f32;
        for k in klo..=khi {
            let m = proc.mag[k];
            if m > peak { peak = m; }
            sum += m;
        }
        let cnt = (khi - klo + 1) as f32;
        let amp = peak * 0.55 + (sum / cnt) * 0.45;
        let tilt = 1.0 + 0.9 * (b as f32 / 63.0);
        let v = (amp * 1.8 * tilt).max(0.0).sqrt().min(1.0);
        let u = (v * 255.0 + 0.5) as u8;
        out[b] = u;
        out[64 + b] = u;
    }
    out
}

fn audio_session(shared: &Arc<Mutex<AudioSnap>>) -> Result<(), ()> {
    unsafe {
        let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(|_| ())?;
        let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole).map_err(|_| ())?;
        let client: IAudioClient = device.Activate(CLSCTX_ALL, None).map_err(|_| ())?;
        let fmt_ptr = client.GetMixFormat().map_err(|_| ())?;
        let wf: WAVEFORMATEX = *fmt_ptr;
        let tag = wf.wFormatTag as u32;
        let bits = wf.wBitsPerSample as u32;
        let ch = wf.nChannels as usize;
        let rate = wf.nSamplesPerSec;
        let block = wf.nBlockAlign as usize;
        let init = client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, 2_000_000, 0, fmt_ptr, None);
        CoTaskMemFree(Some(fmt_ptr as *const c_void));
        init.map_err(|_| ())?;
        if ch == 0 || block == 0 || bits == 0 { return Err(()); }
        let bps = (bits / 8) as usize;
        if block < ch * bps { return Err(()); }
        let kind: u8 = if tag == 3 || (tag == 0xFFFE && bits == 32) {
            0 // float32（Windows 默认混音格式）
        } else if tag == 1 || tag == 0xFFFE {
            match bits { 16 => 1, 24 => 2, 32 => 3, _ => return Err(()) }
        } else {
            return Err(());
        };
        let capture: IAudioCaptureClient = client.GetService().map_err(|_| ())?;
        client.Start().map_err(|_| ())?;
        let mut ring: VecDeque<f32> = VecDeque::with_capacity(FFT_N + 8);
        let mut proc = SpecProc::new();
        let mut last_calc = Instant::now() - Duration::from_millis(50);
        let mut last_packet = Instant::now() - Duration::from_secs(1);
        loop {
            loop {
                let next = match capture.GetNextPacketSize() {
                    Ok(n) => n,
                    Err(_) => { let _ = client.Stop(); return Err(()); }
                };
                if next == 0 { break; }
                let mut data: *mut u8 = std::ptr::null_mut();
                let mut frames: u32 = 0;
                let mut flags: u32 = 0;
                if capture.GetBuffer(&mut data, &mut frames, &mut flags, None, None).is_err() {
                    let _ = client.Stop();
                    return Err(());
                }
                if frames > 0 {
                    let nf = frames as usize;
                    let skip = nf.saturating_sub(FFT_N);
                    let silent = (flags & 2) != 0 || data.is_null();
                    if silent {
                        for _ in skip..nf { push_sample(&mut ring, 0.0); }
                    } else {
                        for i in skip..nf {
                            let base = i * block;
                            let mut sum = 0.0f32;
                            for c in 0..ch {
                                let off = base + c * bps;
                                let v: f32 = match kind {
                                    0 => std::ptr::read_unaligned(data.add(off) as *const f32),
                                    1 => std::ptr::read_unaligned(data.add(off) as *const i16) as f32 / 32768.0,
                                    2 => {
                                        let b0 = *data.add(off) as i32;
                                        let b1 = *data.add(off + 1) as i32;
                                        let b2 = *data.add(off + 2) as i8 as i32;
                                        ((b0 | (b1 << 8) | (b2 << 16)) as f32) / 8388608.0
                                    }
                                    _ => std::ptr::read_unaligned(data.add(off) as *const i32) as f32 / 2147483648.0,
                                };
                                sum += v;
                            }
                            push_sample(&mut ring, sum / ch as f32);
                        }
                    }
                    last_packet = Instant::now();
                }
                let _ = capture.ReleaseBuffer(frames);
            }
            if last_calc.elapsed() >= Duration::from_millis(30) {
                let frame = if last_packet.elapsed() < Duration::from_millis(300) {
                    compute_spectrum(&mut proc, &ring, rate)
                } else {
                    ring.clear();
                    [0u8; 128]
                };
                let ts = now_ms();
                if let Ok(mut g) = shared.lock() {
                    g.ok = true;
                    g.ts_ms = ts;
                    g.frame = frame;
                }
                last_calc = Instant::now();
            }
            thread::sleep(Duration::from_millis(6));
        }
    }
}

fn audio_thread(shared: Arc<Mutex<AudioSnap>>) {
    unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
    loop {
        if audio_session(&shared).is_ok() {
            thread::sleep(Duration::from_millis(500));
        } else {
            if let Ok(mut g) = shared.lock() {
                g.ok = false;
                g.ts_ms = now_ms();
                g.frame = [0u8; 128];
            }
            thread::sleep(Duration::from_millis(1500));
        }
    }
}

// ---------- 歌词接口代理（Edge 以 file:// 打开壁纸时浏览器会拦截第三方接口的 CORS 请求） ----------
fn allowed_proxy_host(host: &str) -> bool {
    let h = host.to_ascii_lowercase();
    ["lrclib.net", "music.163.com", "lyrics.kugou.com"].iter().any(|d| h == *d || h.ends_with(&format!(".{}", d)))
        || h == "kugou.com" || h.ends_with(".kugou.com")
}

fn parse_http_url(url: &str) -> Option<(bool, String, u16, String)> {
    let (rest, https) = if let Some(r) = url.strip_prefix("https://") {
        (r, true)
    } else if let Some(r) = url.strip_prefix("http://") {
        (r, false)
    } else {
        return None;
    };
    let (hostport, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    if hostport.is_empty() || hostport.contains('@') || hostport.contains('[') {
        return None;
    }
    let (host, port) = match hostport.rfind(':') {
        Some(i) => {
            let p: u16 = hostport[i + 1..].parse().ok()?;
            (&hostport[..i], p)
        }
        None => (hostport, if https { 443 } else { 80 }),
    };
    if host.is_empty() || !host.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-') {
        return None;
    }
    let path = match path.find('#') { Some(i) => &path[..i], None => path };
    Some((https, host.to_string(), port, path.to_string()))
}

fn encode_url_path(p: &str) -> String {
    let mut out = String::with_capacity(p.len() + p.len() / 2);
    for b in p.bytes() {
        if b.is_ascii_alphanumeric()
            || matches!(b, b'/' | b'?' | b'&' | b'=' | b'%' | b'.' | b'-' | b'_' | b'~' | b':' | b',' | b'+' | b';' | b'!' | b'$' | b'\'' | b'(' | b')' | b'*' | b'[' | b']' | b'@')
        {
            out.push(b as char);
        } else {
            let _ = write!(out, "%{:02X}", b);
        }
    }
    out
}

struct WinHandle(*mut c_void);
impl Drop for WinHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { let _ = WinHttpCloseHandle(self.0); }
        }
    }
}

fn proxy_fetch_once(url: &str, use_system_proxy: bool) -> Result<Vec<u8>, String> {
    let (https, host, port, path) = parse_http_url(url).ok_or_else(|| "bad url".to_string())?;
    if !allowed_proxy_host(&host) {
        return Err("host not allowed".into());
    }
    let host_w: Vec<u16> = host.encode_utf16().chain(std::iter::once(0)).collect();
    let path_w: Vec<u16> = encode_url_path(&path).encode_utf16().chain(std::iter::once(0)).collect();
    let host_low = host.to_ascii_lowercase();
    let referer = if host_low.ends_with("163.com") {
        "Referer: https://music.163.com/\r\n"
    } else if host_low.ends_with("kugou.com") {
        "Referer: https://www.kugou.com/\r\n"
    } else {
        ""
    };
    let headers_text = format!(
        "Accept: application/json, text/plain, */*\r\nAccept-Language: zh-CN,zh;q=0.9,en;q=0.8\r\nUser-Agent: Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36 Edg/131.0.0.0\r\n{}",
        referer
    );
    let headers: Vec<u16> = headers_text.encode_utf16().collect();
    unsafe {
        let access = if use_system_proxy { WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY } else { WINHTTP_ACCESS_TYPE_NO_PROXY };
        let session = WinHandle(WinHttpOpen(w!("KineticLyrics/1.0"), access, PCWSTR::null(), PCWSTR::null(), 0));
        if session.0.is_null() { return Err("winhttp open failed".into()); }
        let _ = WinHttpSetTimeouts(session.0, 4000, 5000, 5000, 9000);
        let conn = WinHandle(WinHttpConnect(session.0, PCWSTR(host_w.as_ptr()), port, 0));
        if conn.0.is_null() { return Err("winhttp connect failed".into()); }
        let flags = if https { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) };
        let req = WinHandle(WinHttpOpenRequest(conn.0, w!("GET"), PCWSTR(path_w.as_ptr()), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), flags));
        if req.0.is_null() { return Err("winhttp open request failed".into()); }
        let policy: u32 = WINHTTP_OPTION_REDIRECT_POLICY_ALWAYS;
        let _ = WinHttpSetOption(Some(req.0 as *const c_void), WINHTTP_OPTION_REDIRECT_POLICY, Some(&policy.to_le_bytes()));
        WinHttpSendRequest(req.0, Some(&headers), None, 0, 0, 0).map_err(|e| format!("send: {}", e.message()))?;
        WinHttpReceiveResponse(req.0, std::ptr::null_mut()).map_err(|e| format!("recv: {}", e.message()))?;
        let mut status: u32 = 0;
        let mut slen = std::mem::size_of::<u32>() as u32;
        let _ = WinHttpQueryHeaders(req.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, PCWSTR::null(), Some(&mut status as *mut u32 as *mut c_void), &mut slen, std::ptr::null_mut());
        if status < 200 || status >= 300 {
            return Err(format!("http {}", status));
        }
        let mut body = Vec::new();
        let mut buf = [0u8; 8192];
        loop {
            let mut n: u32 = 0;
            WinHttpReadData(req.0, buf.as_mut_ptr() as *mut c_void, buf.len() as u32, &mut n)
                .map_err(|e| format!("read: {}", e.message()))?;
            if n == 0 { break; }
            body.extend_from_slice(&buf[..n as usize]);
            if body.len() > 4 * 1024 * 1024 {
                return Err("response too large".into());
            }
        }
        Ok(body)
    }
}

fn proxy_fetch(url: &str) -> Result<Vec<u8>, String> {
    // 直连与系统代理同时尝试，谁先成功用谁：既不被某些电脑的自动代理/WPAD 拖慢，也能兼容需要系统代理的网络
    let (tx, rx) = mpsc::channel::<Result<Vec<u8>, String>>();
    for sys in [false, true] {
        let u = url.to_string();
        let t = tx.clone();
        thread::spawn(move || {
            let r = proxy_fetch_once(&u, sys).map_err(|e| if sys { format!("proxy {}", e) } else { format!("direct {}", e) });
            let _ = t.send(r);
        });
    }
    drop(tx);
    let mut errs: Vec<String> = Vec::new();
    for _ in 0..2 {
        match rx.recv_timeout(Duration::from_millis(10000)) {
            Ok(Ok(body)) => return Ok(body),
            Ok(Err(e)) => errs.push(e),
            Err(_) => { errs.push("timeout".into()); break; }
        }
    }
    Err(errs.join(" / "))
}

fn write_response(stream: &mut TcpStream, status: &str, mime: &str, body: &[u8]) {
    let mut head = String::with_capacity(256);
    let _ = write!(
        head,
        "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET, OPTIONS\r\nAccess-Control-Allow-Headers: *\r\nAccess-Control-Allow-Private-Network: true\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        status, mime, body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    if !body.is_empty() { let _ = stream.write_all(body); }
    let _ = stream.flush();
}

fn handle_client(mut stream: TcpStream, shared: &Arc<Mutex<Snapshot>>, audio: &Arc<Mutex<AudioSnap>>) {
    let _ = stream.set_read_timeout(Some(Duration::from_millis(800)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(1500)));
    let mut buf = Vec::with_capacity(1024);
    let mut tmp = [0u8; 1024];
    loop {
        match stream.read(&mut tmp) {
            Ok(0) => break,
            Ok(n) => {
                let room = 16384usize.saturating_sub(buf.len());
                buf.extend_from_slice(&tmp[..n.min(room)]);
                if buf.len() >= 16384 || buf.windows(4).any(|w| w == b"\r\n\r\n") { break; }
            }
            Err(_) => break,
        }
    }
    if buf.is_empty() { return; }
    let head = String::from_utf8_lossy(&buf);
    let first = head.lines().next().unwrap_or("");
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("/");
    let (path, query) = match target.find('?') {
        Some(i) => (&target[..i], &target[i + 1..]),
        None => (target, ""),
    };
    if method.eq_ignore_ascii_case("OPTIONS") {
        write_response(&mut stream, "204 No Content", "text/plain; charset=utf-8", &[]);
        return;
    }
    match path {
        "/state" => {
            let json = match shared.lock() {
                Ok(g) => state_json(&g),
                Err(_) => "{\"ok\":false,\"ts\":0,\"sessions\":[]}".to_string(),
            };
            write_response(&mut stream, "200 OK", "application/json; charset=utf-8", json.as_bytes());
        }
        "/ping" => {
            let body = format!("ok {}", VERSION);
            write_response(&mut stream, "200 OK", "text/plain; charset=utf-8", body.as_bytes());
        }
        "/version" => {
            let body = format!("{{\"ok\":true,\"version\":\"{}\",\"proxy\":true,\"audio\":true}}", VERSION);
            write_response(&mut stream, "200 OK", "application/json; charset=utf-8", body.as_bytes());
        }
        "/audio-stream" => {
            let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream; charset=utf-8\r\nCache-Control: no-store\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET, OPTIONS\r\nAccess-Control-Allow-Headers: *\r\nAccess-Control-Allow-Private-Network: true\r\nTransfer-Encoding: chunked\r\nConnection: keep-alive\r\nX-Accel-Buffering: no\r\n\r\n";
            if stream.write_all(head.as_bytes()).is_err() || stream.flush().is_err() { return; }
            let mut last_ts: i64 = -1;
            let mut last_ok: bool = false;
            loop {
                let (ok, ts, frame) = match audio.lock() {
                    Ok(g) => (g.ok, g.ts_ms, g.frame),
                    Err(_) => (false, 0, [0u8; 128]),
                };
                if ok != last_ok || (ok && ts != last_ts) {
                    let mut line = String::with_capacity(632);
                    line.push_str("data: ");
                    if ok {
                        line.push('1');
                        for v in frame.iter() {
                            line.push(',');
                            let _ = write!(line, "{}", v);
                        }
                    } else {
                        line.push('0');
                    }
                    line.push_str("\n\n");
                    // HTTP/1.1 分块传输：浏览器（Chromium/Edge）需要明确的消息边界才会实时派发 SSE 事件
                    let chunk = format!("{:x}\r\n{}\r\n", line.len(), line);
                    if stream.write_all(chunk.as_bytes()).is_err() || stream.flush().is_err() { break; }
                    last_ok = ok;
                    last_ts = ts;
                }
                thread::sleep(Duration::from_millis(16));
            }
            return;
        }
        "/pick" => {
            let kind = query_param(query, "kind");
            let body = pick_response(if kind == "video" { "video" } else { "image" });
            write_response(&mut stream, "200 OK", "application/json; charset=utf-8", body.as_bytes());
        }
        "/proxy" => {
            let url = query_param(query, "url");
            match proxy_fetch(&url) {
                Ok(body) => write_response(&mut stream, "200 OK", "application/json; charset=utf-8", &body),
                Err(e) => {
                    let body = format!("{{\"ok\":false,\"error\":{}}}", json_quote(&e));
                    write_response(&mut stream, "502 Bad Gateway", "application/json; charset=utf-8", body.as_bytes());
                }
            }
        }
        "/thumb" => {
            let app = query_param(query, "app");
            let ver = query_param(query, "v");
            let thumb = match shared.lock() {
                Ok(g) => {
                    let by_ver = if ver.is_empty() {
                        None
                    } else {
                        g.thumbs_ver.get(&format!("{}\n{}", app, ver)).cloned()
                    };
                    // 指定版本在途请求找不到时，退回该应用当前封面；都没有才 404
                    by_ver.or_else(|| g.thumbs.get(&app).cloned())
                }
                Err(_) => None,
            };
            match thumb {
                Some(t) => write_response(&mut stream, "200 OK", t.mime, &t.bytes),
                None => write_response(&mut stream, "404 Not Found", "text/plain", b"not found"),
            }
        }
        _ => write_response(&mut stream, "200 OK", "text/plain; charset=utf-8", b"Kinetic Lyrics audio source helper"),
    }
}

fn json_quote(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    json_str(s, &mut o);
    o
}

// 弹出 Windows 原生“打开文件”对话框，返回用户选择的完整路径；None 表示取消
fn pick_file_dialog(kind: &str) -> Result<Option<String>, String> {
    let video = kind == "video";
    let title = if video { "选择背景视频" } else { "选择背景图片" };
    let filter = if video {
        "视频文件\0*.mp4;*.webm;*.mov;*.m4v;*.mkv;*.avi\0所有文件\0*.*\0\0"
    } else {
        "图片文件\0*.jpg;*.jpeg;*.png;*.webp;*.bmp;*.gif;*.avif\0所有文件\0*.*\0\0"
    };
    let title_w: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
    // filter 字符串本身已包含 \0 分隔符与末尾双 \0，这里只保证整体以 0 结尾
    let filter_w: Vec<u16> = filter.encode_utf16().chain(std::iter::once(0)).collect();
    let mut buf = vec![0u16; 32768];
    let mut ofn = OPENFILENAMEW::default();
    ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
    // 挂到当前前台窗口上，保证对话框弹在最前面而不是藏在其他窗口后面
    ofn.hwndOwner = unsafe { GetForegroundWindow() };
    ofn.lpstrFilter = PCWSTR(filter_w.as_ptr());
    ofn.nFilterIndex = 1;
    ofn.lpstrFile = PWSTR(buf.as_mut_ptr());
    ofn.nMaxFile = buf.len() as u32;
    ofn.lpstrTitle = PCWSTR(title_w.as_ptr());
    ofn.Flags = OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_HIDEREADONLY;
    let ok = unsafe { GetOpenFileNameW(&mut ofn) };
    if ok.as_bool() {
        let len = buf.iter().position(|&c| c == 0).unwrap_or(0);
        let path = String::from_utf16_lossy(&buf[..len]);
        if path.is_empty() { Ok(None) } else { Ok(Some(path)) }
    } else {
        let err = unsafe { CommDlgExtendedError() };
        if err.0 == 0 { Ok(None) } else { Err(format!("dialog error 0x{:x}", err.0)) }
    }
}

fn pick_response(kind: &str) -> String {
    match pick_file_dialog(kind) {
        Ok(Some(p)) => format!("{{\"ok\":true,\"path\":{}}}", json_quote(&p)),
        Ok(None) => "{\"ok\":false,\"cancelled\":true}".to_string(),
        Err(e) => format!("{{\"ok\":false,\"error\":{}}}", json_quote(&e)),
    }
}

// 端口被占用时先确认是否已是同版本助手；若是旧版本则结束旧进程后接管端口，避免新版双击后静默退出
fn existing_helper_reply() -> String {
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], PORT));
    let mut s = match TcpStream::connect_timeout(&addr, Duration::from_millis(400)) {
        Ok(s) => s,
        Err(_) => return String::new(),
    };
    let _ = s.set_read_timeout(Some(Duration::from_millis(600)));
    let _ = s.set_write_timeout(Some(Duration::from_millis(400)));
    if s.write_all(b"GET /ping HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n").is_err() {
        return String::new();
    }
    let mut buf = Vec::new();
    let mut tmp = [0u8; 256];
    for _ in 0..4 {
        match s.read(&mut tmp) {
            Ok(0) | Err(_) => break,
            Ok(n) => { buf.extend_from_slice(&tmp[..n]); if buf.len() > 1024 { break; } }
        }
    }
    let text = String::from_utf8_lossy(&buf);
    text.split("\r\n\r\n").nth(1).unwrap_or("").trim().to_string()
}

fn kill_other_helpers() {
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    let me = std::process::id();
    let out = Command::new("tasklist")
        .args(["/FI", "IMAGENAME eq audio-source-helper.exe", "/FO", "CSV", "/NH"])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    let out = match out { Ok(o) => o, Err(_) => return };
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        let cols: Vec<&str> = line.split("\",\"").collect();
        if cols.len() < 2 { continue; }
        let name = cols[0].trim_matches('"');
        if !name.eq_ignore_ascii_case("audio-source-helper.exe") { continue; }
        if let Ok(pid) = cols[1].parse::<u32>() {
            if pid != me {
                let _ = Command::new("taskkill")
                    .args(["/PID", &pid.to_string(), "/F"])
                    .creation_flags(CREATE_NO_WINDOW)
                    .output();
            }
        }
    }
}

fn main() {
    // 端口已被占用：同版本说明助手已在运行，直接退出；旧版本则替换掉，保证新功能（歌词代理）可用
    let mut bound = TcpListener::bind(("127.0.0.1", PORT));
    if bound.is_err() {
        let reply = existing_helper_reply();
        if reply.contains(VERSION) {
            return;
        }
        kill_other_helpers();
        for _ in 0..16 {
            thread::sleep(Duration::from_millis(250));
            if let Ok(l) = TcpListener::bind(("127.0.0.1", PORT)) {
                bound = Ok(l);
                break;
            }
        }
    }
    let listener = match bound {
        Ok(l) => l,
        Err(_) => return,
    };
    let shared = Arc::new(Mutex::new(Snapshot::empty()));
    let audio = Arc::new(Mutex::new(AudioSnap::new()));
    let audio_bg = audio.clone();
    thread::spawn(move || audio_thread(audio_bg));
    let sh = shared.clone();
    thread::spawn(move || {
        for stream in listener.incoming() {
            if let Ok(s) = stream {
                // 每个连接独立线程处理，封面/state/音频流并发互不阻塞
                let sh2 = sh.clone();
                let au2 = audio.clone();
                thread::spawn(move || handle_client(s, &sh2, &au2));
            }
        }
    });

    let mut mgr: Option<SessionManager> = None;
    let mut cache = PollCache::new();
    loop {
        match poll_once(&mut mgr, &mut cache) {
            Some(snap) => {
                if let Ok(mut g) = shared.lock() {
                    *g = snap;
                }
            }
            None => {
                if let Ok(mut g) = shared.lock() {
                    g.ok = false;
                }
            }
        }
        thread::sleep(Duration::from_millis(POLL_MS));
    }
}
