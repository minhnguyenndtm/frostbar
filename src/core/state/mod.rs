mod models;
pub use models::*;

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, AtomicUsize, Ordering};
use std::sync::{Arc, RwLock};

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

use crate::core::apps::AppShortcut;
use crate::core::config::{BorderConfig, Config};
use crate::core::i18n::Lang;

pub const MAX_CLIPBOARD_HISTORY: usize = 25;
pub const MAX_CLIPBOARD_TOTAL: usize = 50;
pub const MAX_CLIPBOARD_CHARS: usize = 4096;
pub const MAX_CLIPBOARD_BYTES: usize = 8192;
pub const MAX_CLIPBOARD_IMAGES: usize = 8;
pub const MAX_CLIPBOARD_IMAGE_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_CLIPBOARD_IMAGE_TOTAL_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_CLIPBOARD_IMAGE_DIM: u32 = 4096;

pub const WM_APP_DIRTY: u32 = WM_APP + 1;
pub const WM_OPEN_WALLPAPERS: u32 = WM_APP + 2;
pub const WM_TOGGLE_DESKTOP: u32 = WM_APP + 3;
pub const WM_RELOAD_CONFIG: u32 = WM_APP + 4;
pub const WM_OPEN_PALETTE: u32 = WM_APP + 5;
pub const WM_SWITCHER_STEP: u32 = WM_APP + 6;
pub const WM_SWITCHER_COMMIT: u32 = WM_APP + 7;
pub const WM_SWITCHER_CANCEL: u32 = WM_APP + 8;
pub const WM_SWITCHER_CLOSE: u32 = WM_APP + 21;
pub const WM_OPEN_SETTINGS: u32 = WM_APP + 22;
pub const WM_OPEN_SWITCHER: u32 = WM_APP + 23;
pub const WM_OPEN_CHEATSHEET: u32 = WM_APP + 9;
pub const WM_OPEN_NOTES: u32 = WM_APP + 10;
pub const WM_OPEN_OVERVIEW: u32 = WM_APP + 11;
pub const WM_OPEN_CLIPBOARD: u32 = WM_APP + 12;
pub const WM_PICK_COLOR: u32 = WM_APP + 13;
pub const WM_AUDIO_NEXT_OUTPUT: u32 = WM_APP + 14;
pub const WM_AUDIO_TOGGLE_MUTE: u32 = WM_APP + 15;
pub const WM_AUDIO_TOGGLE_MIC_MUTE: u32 = WM_APP + 24;
pub const WM_MEDIA_CMD: u32 = WM_APP + 16;
pub const WM_BRIGHTNESS_CMD: u32 = WM_APP + 17;
pub const WM_SYS_TOGGLE_CMD: u32 = WM_APP + 18;
pub const WM_VOLUME_CMD: u32 = WM_APP + 19;

pub const DIRTY_WM: usize = 1 << 0;
pub const DIRTY_SYSINFO: usize = 1 << 1;
pub const DIRTY_AUDIO: usize = 1 << 2;
pub const DIRTY_MEDIA: usize = 1 << 3;
pub const DIRTY_SYSTRAY: usize = 1 << 4;
pub const DIRTY_SYSSTATE: usize = 1 << 5;
pub const DIRTY_WALLPAPERS: usize = 1 << 6;
pub const DIRTY_VIZ: usize = 1 << 7;
pub const DIRTY_TOAST: usize = 1 << 8;
pub const DIRTY_BORDERS: usize = 1 << 9;
pub const DIRTY_THEME: usize = 1 << 10;
pub const DIRTY_CLIPBOARD: usize = 1 << 11;

pub const TIMER_BRIGHT: usize = 3;
pub const TIMER_ANIM: usize = 4;
pub const TIMER_POPUP_FOCUS_RECHECK: usize = 0xF0C5;

pub const POPUP_NONE: u8 = 0;
pub const POPUP_CONTROL: u8 = 1;
pub const POPUP_SYSTEM: u8 = 2;
pub const POPUP_MEDIA: u8 = 3;
pub const POPUP_OTHER: u8 = 4;

pub struct AppState {
    pub config: RwLock<Config>,
    lang: AtomicU8, // 0 = En, 1 = Vi
    active_popup: Arc<AtomicU8>,
    switcher_active: Arc<AtomicBool>,
    try_mode: AtomicBool,
    fullscreen_paused: AtomicBool,
    pub ipc_hwnd: AtomicU64,
    self_clip_in_flight: AtomicBool,
    self_clip_before: AtomicU32,
    self_clip_seq: AtomicU32,
    self_cfg_mtime: std::sync::Mutex<Option<std::time::SystemTime>>,
    pub pending_dirty: AtomicUsize,
    pub viz_bars: AtomicU64, // 8 bytes, each 0..=9
    viz_gate: (std::sync::Mutex<bool>, std::sync::Condvar),
    pub wm: RwLock<WmState>,
    pub sysinfo: RwLock<SysInfoState>,
    pub audio: RwLock<AudioState>,
    pub media: RwLock<MediaState>,
    pub control: RwLock<ControlState>,
    pub tray: RwLock<Vec<TrayItem>>,
    pub toast: RwLock<Option<ToastMessage>>,
    pub borders: RwLock<Vec<BorderTarget>>,
    pub live_borders_cfg: RwLock<BorderConfig>,
    pub clipboard_history: RwLock<VecDeque<ClipboardEntry>>,
    pub start_apps: RwLock<Vec<AppShortcut>>,
    pub palette_frecency: RwLock<crate::core::palette::PaletteFrecency>,
    pub pomodoro: RwLock<PomodoroState>,
    pub custom_pill_text: RwLock<String>,
}

impl AppState {
    pub fn new(config: Config) -> Self {
        let lang_code = if config.lang() == Lang::Vi { 1 } else { 0 };
        let borders_cfg = config.borders.clone();
        let viz_wanted = config.visualizer_enabled && config.bar_modules.visualizer;
        Self {
            config: RwLock::new(config),
            lang: AtomicU8::new(lang_code),
            active_popup: Arc::new(AtomicU8::new(POPUP_NONE)),
            switcher_active: Arc::new(AtomicBool::new(false)),
            try_mode: AtomicBool::new(false),
            fullscreen_paused: AtomicBool::new(false),
            ipc_hwnd: AtomicU64::new(0),
            self_clip_in_flight: AtomicBool::new(false),
            self_clip_before: AtomicU32::new(0),
            self_clip_seq: AtomicU32::new(0),
            self_cfg_mtime: std::sync::Mutex::new(None),
            pending_dirty: AtomicUsize::new(0),
            viz_bars: AtomicU64::new(0),
            viz_gate: (std::sync::Mutex::new(viz_wanted), std::sync::Condvar::new()),
            wm: RwLock::new(WmState {
                tiling_direction: "horizontal".into(),
                ..Default::default()
            }),
            sysinfo: RwLock::new(SysInfoState::default()),
            audio: RwLock::new(AudioState::default()),
            media: RwLock::new(MediaState::default()),
            control: RwLock::new(ControlState {
                dark_mode: true,
                ..Default::default()
            }),
            tray: RwLock::new(Vec::new()),
            toast: RwLock::new(None),
            borders: RwLock::new(Vec::new()),
            live_borders_cfg: RwLock::new(borders_cfg),
            clipboard_history: RwLock::new(VecDeque::new()),
            start_apps: RwLock::new(Vec::new()),
            palette_frecency: RwLock::new(crate::core::palette::PaletteFrecency::load_default()),
            pomodoro: RwLock::new(PomodoroState::default()),
            custom_pill_text: RwLock::new(String::new()),
        }
    }

    pub fn lang(&self) -> Lang {
        if self.lang.load(Ordering::Relaxed) == 1 {
            Lang::Vi
        } else {
            Lang::En
        }
    }

    pub fn set_lang(&self, lang: Lang) {
        self.lang
            .store(if lang == Lang::Vi { 1 } else { 0 }, Ordering::Relaxed);
    }

    pub fn set_active_popup(&self, popup: u8) {
        self.active_popup.store(popup, Ordering::Release);
    }

    pub fn active_popup(&self) -> u8 {
        self.active_popup.load(Ordering::Acquire)
    }

    pub fn active_popup_flag(&self) -> Arc<AtomicU8> {
        self.active_popup.clone()
    }

    pub fn set_switcher_active(&self, active: bool) {
        self.switcher_active.store(active, Ordering::Release);
    }

    pub fn switcher_active(&self) -> bool {
        self.switcher_active.load(Ordering::Acquire)
    }

    pub fn switcher_active_flag(&self) -> Arc<AtomicBool> {
        self.switcher_active.clone()
    }

    pub fn is_control_popup_open(&self) -> bool {
        self.active_popup() == POPUP_CONTROL
    }

    pub fn is_system_popup_open(&self) -> bool {
        self.active_popup() == POPUP_SYSTEM
    }

    pub fn is_media_popup_open(&self) -> bool {
        self.active_popup() == POPUP_MEDIA
    }

    /// Arms self-copy echo suppression BEFORE `CloseClipboard()` to avoid the race where
    /// `WM_CLIPBOARDUPDATE` arrives before `finish_self_clipboard_write()` runs.
    pub fn begin_self_clipboard_write(&self, seq_before_close: u32) {
        self.self_clip_seq.store(0, Ordering::Release);
        self.self_clip_before
            .store(seq_before_close, Ordering::Release);
        self.self_clip_in_flight.store(true, Ordering::Release);
    }

    /// Finalizes suppression with the sequence number AFTER `CloseClipboard()` (which bumps
    /// the sequence when Windows synthesizes `CF_LOCALE`/`CF_TEXT`/`CF_OEMTEXT`).
    /// Does not re-arm if `WM_CLIPBOARDUPDATE` already consumed the in-flight write.
    pub fn finish_self_clipboard_write(&self, seq_after_close: u32) {
        if self.self_clip_in_flight.swap(false, Ordering::AcqRel) {
            self.self_clip_before.store(0, Ordering::Release);
            self.self_clip_seq.store(seq_after_close, Ordering::Release);
        }
    }

    #[cfg(test)]
    pub fn mark_self_clipboard_seq(&self, seq: u32) {
        self.self_clip_in_flight.store(false, Ordering::Release);
        self.self_clip_before.store(0, Ordering::Release);
        self.self_clip_seq.store(seq, Ordering::Release);
    }

    pub fn consume_self_clipboard_seq(&self, seq: u32) -> bool {
        if seq == 0 {
            return false;
        }
        if self.self_clip_in_flight.load(Ordering::Acquire) {
            let before = self.self_clip_before.load(Ordering::Acquire);
            if before != 0
                && seq.wrapping_sub(before) < 16
                && self.self_clip_in_flight.swap(false, Ordering::AcqRel)
            {
                self.self_clip_before.store(0, Ordering::Release);
                self.self_clip_seq.store(0, Ordering::Release);
                return true;
            }
        }
        self.self_clip_seq
            .compare_exchange(seq, 0, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }

    pub fn note_self_config_mtime(&self, mtime: Option<std::time::SystemTime>) {
        if let Ok(mut g) = self.self_cfg_mtime.lock() {
            *g = mtime;
        }
    }

    pub fn consume_self_config_mtime(&self, mtime: std::time::SystemTime) -> bool {
        if let Ok(mut g) = self.self_cfg_mtime.lock() {
            if *g == Some(mtime) {
                *g = None;
                return true;
            }
        }
        false
    }

    pub fn config_snapshot(&self) -> Config {
        self.config.read().map(|c| c.clone()).unwrap_or_default()
    }

    pub fn bar_metrics(&self) -> (i32, i32) {
        self.config
            .read()
            .map(|c| (c.bar_height, c.bar_offset_y))
            .unwrap_or((32, 6))
    }

    pub fn is_try_mode(&self) -> bool {
        self.try_mode.load(Ordering::Acquire)
    }

    pub fn set_try_mode(&self, on: bool) {
        self.try_mode.store(on, Ordering::Release);
    }

    pub fn bar_is_bottom(&self) -> bool {
        self.config
            .read()
            .map(|c| c.bar_is_bottom())
            .unwrap_or(false)
    }

    pub fn hide_taskbar(&self) -> bool {
        if self.is_try_mode() {
            return false;
        }
        self.config.read().map(|c| c.hide_taskbar).unwrap_or(true)
    }

    pub fn is_fullscreen_paused(&self) -> bool {
        self.fullscreen_paused.load(Ordering::Acquire)
    }

    pub fn set_fullscreen_paused(&self, paused: bool) {
        if self.fullscreen_paused.swap(paused, Ordering::AcqRel) != paused {
            self.sync_viz_gate();
        }
    }

    fn sync_viz_gate(&self) {
        let wanted = self
            .config
            .read()
            .map(|c| c.visualizer_enabled && c.bar_modules.visualizer)
            .unwrap_or(false)
            && !self.is_fullscreen_paused();
        self.set_viz_wanted(wanted);
    }

    pub fn update_config(&self, cfg: Config) {
        let lang = cfg.lang();
        let borders = cfg.borders.clone();
        let viz_wanted =
            cfg.visualizer_enabled && cfg.bar_modules.visualizer && !self.is_fullscreen_paused();
        if let Ok(mut g) = self.config.write() {
            *g = cfg;
        }
        if let Ok(mut b) = self.live_borders_cfg.write() {
            *b = borders;
        }
        self.set_lang(lang);
        self.set_viz_wanted(viz_wanted);
    }

    pub fn viz_wanted(&self) -> bool {
        self.viz_gate.0.lock().map(|g| *g).unwrap_or(false)
    }

    pub fn set_viz_wanted(&self, wanted: bool) {
        if let Ok(mut g) = self.viz_gate.0.lock() {
            if *g != wanted {
                *g = wanted;
                self.viz_gate.1.notify_all();
            }
        }
        if !wanted {
            self.set_viz_bars([0; 8]);
            self.notify(DIRTY_VIZ);
        }
    }

    pub fn wait_until_viz_wanted(&self) {
        if let Ok(mut g) = self.viz_gate.0.lock() {
            while !*g {
                g = match self.viz_gate.1.wait(g) {
                    Ok(guard) => guard,
                    Err(poisoned) => poisoned.into_inner(),
                };
            }
        }
    }

    pub fn set_ipc_hwnd(&self, hwnd: HWND) {
        self.ipc_hwnd
            .store(hwnd.0 as usize as u64, Ordering::Release);
        if self.pending_dirty.load(Ordering::Acquire) != 0 && !hwnd.0.is_null() {
            unsafe {
                let _ = PostMessageW(hwnd, WM_APP_DIRTY, WPARAM(0), LPARAM(0));
            }
        }
    }

    pub fn notify(&self, flag: usize) {
        let prev = self.pending_dirty.fetch_or(flag, Ordering::AcqRel);
        if prev == 0 {
            let raw = self.ipc_hwnd.load(Ordering::Acquire) as usize;
            if raw != 0 {
                unsafe {
                    let _ = PostMessageW(HWND(raw as _), WM_APP_DIRTY, WPARAM(0), LPARAM(0));
                }
            }
        }
    }

    pub fn take_dirty(&self) -> usize {
        self.pending_dirty.swap(0, Ordering::AcqRel)
    }

    pub fn set_viz_bars(&self, bars: [u8; 8]) {
        let packed = u64::from_le_bytes(bars);
        self.viz_bars.store(packed, Ordering::Relaxed);
    }

    pub fn get_viz_bars(&self) -> [u8; 8] {
        self.viz_bars.load(Ordering::Relaxed).to_le_bytes()
    }

    pub fn set_toast(&self, text: impl Into<String>, is_error: bool, ms: u64) {
        if let Ok(mut guard) = self.toast.write() {
            *guard = Some(ToastMessage {
                text: text.into(),
                is_error,
                expires_at: std::time::Instant::now() + std::time::Duration::from_millis(ms),
            });
        }
        self.notify(DIRTY_TOAST);
    }

    pub fn push_clipboard_entry(&self, text: String) {
        self.push_clipboard_entry_kind(text, ClipboardKind::Text, MAX_CLIPBOARD_HISTORY);
    }

    pub fn record_clipboard_entry(&self, text: String) -> bool {
        self.record_clipboard_entry_kind(text, ClipboardKind::Text)
    }

    pub fn record_clipboard_entry_kind(&self, text: String, kind: ClipboardKind) -> bool {
        let (enabled, limit) = self
            .config
            .read()
            .map(|c| (c.clipboard_history, c.clipboard_history_limit.clamp(5, 50)))
            .unwrap_or((false, 20));
        if !enabled {
            return false;
        }
        self.push_clipboard_entry_kind(text, kind, limit)
    }

    pub fn push_clipboard_entry_kind(
        &self,
        text: String,
        kind: ClipboardKind,
        limit: usize,
    ) -> bool {
        if text.trim().is_empty()
            || text.len() > MAX_CLIPBOARD_BYTES
            || text.chars().count() > MAX_CLIPBOARD_CHARS
        {
            return false;
        }
        let unpinned_cap = limit.clamp(5, MAX_CLIPBOARD_TOTAL);
        if let Ok(mut hist) = self.clipboard_history.write() {
            let was_pinned = hist
                .iter()
                .find(|e| e.text == text)
                .is_some_and(|e| e.pinned);
            hist.retain(|e| e.text != text);
            hist.push_front(ClipboardEntry {
                text,
                pinned: was_pinned,
                kind,
                image: None,
            });
            // Keep pinned entries intact; evict only oldest unpinned beyond cap.
            let pinned_count = hist.iter().filter(|e| e.pinned).count();
            let effective_unpinned_cap =
                unpinned_cap.min(MAX_CLIPBOARD_TOTAL.saturating_sub(pinned_count));
            let mut unpinned_seen = 0usize;
            hist.retain(|e| {
                if e.pinned {
                    true
                } else {
                    unpinned_seen += 1;
                    unpinned_seen <= effective_unpinned_cap
                }
            });
            return true;
        }
        false
    }

    pub fn record_clipboard_image(&self, image: std::sync::Arc<ClipboardImage>) -> bool {
        let (enabled, limit) = self
            .config
            .read()
            .map(|c| (c.clipboard_history, c.clipboard_history_limit.clamp(5, 50)))
            .unwrap_or((false, 20));
        if !enabled {
            return false;
        }
        let added = self.push_clipboard_image(image, limit);
        if added {
            self.notify(DIRTY_CLIPBOARD);
        }
        added
    }

    pub fn push_clipboard_image(
        &self,
        image: std::sync::Arc<ClipboardImage>,
        limit: usize,
    ) -> bool {
        if image.width == 0
            || image.height == 0
            || image.width > MAX_CLIPBOARD_IMAGE_DIM
            || image.height > MAX_CLIPBOARD_IMAGE_DIM
            || image.png.is_empty()
            || image.png.len() > MAX_CLIPBOARD_IMAGE_BYTES
        {
            return false;
        }
        let key = format_clipboard_image_key(image.width, image.height, image.hash);
        let unpinned_cap = limit.clamp(5, MAX_CLIPBOARD_TOTAL);
        if let Ok(mut hist) = self.clipboard_history.write() {
            let was_pinned = hist
                .iter()
                .find(|e| e.text == key)
                .is_some_and(|e| e.pinned);
            hist.retain(|e| e.text != key);
            hist.push_front(ClipboardEntry {
                text: key,
                pinned: was_pinned,
                kind: ClipboardKind::Image,
                image: Some(image),
            });
            let pinned_count = hist.iter().filter(|e| e.pinned).count();
            let effective_unpinned_cap =
                unpinned_cap.min(MAX_CLIPBOARD_TOTAL.saturating_sub(pinned_count));
            let mut unpinned_seen = 0usize;
            let mut unpinned_imgs = 0usize;
            let mut unpinned_img_bytes = 0usize;
            hist.retain(|e| {
                if e.pinned {
                    return true;
                }
                unpinned_seen += 1;
                if unpinned_seen > effective_unpinned_cap {
                    return false;
                }
                if e.kind == ClipboardKind::Image {
                    let bytes = e.image.as_ref().map_or(0, |i| i.png.len());
                    unpinned_imgs += 1;
                    // Always keep the newest unpinned image even if close to the total cap.
                    if unpinned_imgs > MAX_CLIPBOARD_IMAGES
                        || (unpinned_imgs > 1
                            && unpinned_img_bytes.saturating_add(bytes)
                                > MAX_CLIPBOARD_IMAGE_TOTAL_BYTES)
                    {
                        return false;
                    }
                    unpinned_img_bytes = unpinned_img_bytes.saturating_add(bytes);
                }
                true
            });
            return true;
        }
        false
    }

    pub fn clipboard_entry(&self, key: &str) -> Option<ClipboardEntry> {
        self.clipboard_history
            .read()
            .ok()
            .and_then(|h| h.iter().find(|e| e.text == key).cloned())
    }

    pub fn clipboard_entry_kind(&self, text: &str) -> ClipboardKind {
        self.clipboard_history
            .read()
            .ok()
            .and_then(|h| h.iter().find(|e| e.text == text).map(|e| e.kind))
            .unwrap_or(ClipboardKind::Text)
    }

    pub fn toggle_clipboard_pin(&self, text: &str) -> bool {
        if let Ok(mut hist) = self.clipboard_history.write() {
            if let Some(entry) = hist.iter_mut().find(|e| e.text == text) {
                entry.pinned = !entry.pinned;
                return entry.pinned;
            }
        }
        false
    }

    pub fn delete_clipboard_entry(&self, text: &str) -> bool {
        if let Ok(mut hist) = self.clipboard_history.write() {
            let before = hist.len();
            hist.retain(|e| e.text != text);
            return hist.len() != before;
        }
        false
    }

    pub fn clear_clipboard_history(&self, include_pinned: bool) -> usize {
        if let Ok(mut hist) = self.clipboard_history.write() {
            let before = hist.len();
            if include_pinned {
                hist.clear();
            } else {
                hist.retain(|e| e.pinned);
            }
            return before - hist.len();
        }
        0
    }

    pub fn clipboard_entries_snapshot(&self) -> Vec<ClipboardEntry> {
        self.clipboard_history
            .read()
            .map(|h| {
                let mut out: Vec<ClipboardEntry> = h.iter().filter(|e| e.pinned).cloned().collect();
                out.extend(h.iter().filter(|e| !e.pinned).cloned());
                out
            })
            .unwrap_or_default()
    }

    pub fn clipboard_snapshot(&self) -> Vec<String> {
        self.clipboard_entries_snapshot()
            .into_iter()
            .map(|e| e.text)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_label_uses_artist_and_title_when_both_present() {
        let media = MediaState {
            artist: "M83".into(),
            title: "Midnight City".into(),
            ..Default::default()
        };
        assert_eq!(media.display_label(), "M83 – Midnight City");
    }

    #[test]
    fn display_label_falls_back_to_title() {
        let media = MediaState {
            title: "Midnight City".into(),
            ..Default::default()
        };
        assert_eq!(media.display_label(), "Midnight City");

        let media = MediaState {
            artist: "M83".into(),
            ..Default::default()
        };
        assert_eq!(media.display_label(), "");
    }

    #[test]
    fn parse_clipboard_color_supports_hex_and_rgb_formats() {
        assert_eq!(parse_clipboard_color("#f0a"), Some((255, 0, 170)));
        assert_eq!(parse_clipboard_color(" #38BDF8 "), Some((0x38, 0xBD, 0xF8)));
        assert_eq!(parse_clipboard_color("#112233CC"), Some((0x11, 0x22, 0x33)));
        assert_eq!(parse_clipboard_color("rgb(12, 34, 56)"), Some((12, 34, 56)));
        assert_eq!(
            parse_clipboard_color("RGBA(255, 128, 0, 0.5)"),
            Some((255, 128, 0))
        );
        assert_eq!(parse_clipboard_color("#12345"), None);
        assert_eq!(parse_clipboard_color("rgb(300, 0, 0)"), None);
        assert_eq!(parse_clipboard_color("hello world"), None);
    }

    #[test]
    fn clipboard_files_label_and_kind_roundtrip() {
        let single = r"C:\Users\demo\Documents\report.pdf";
        assert_eq!(format_clipboard_files_label(single), "report.pdf");
        let multi = "C:\\a\\one.png\nC:\\a\\two.png\nC:\\b\\three.png";
        assert_eq!(format_clipboard_files_label(multi), "one.png (+2)");
        assert_eq!(clipboard_file_paths(multi).len(), 3);

        let cfg = Config {
            clipboard_history: true,
            ..Default::default()
        };
        let state = AppState::new(cfg);
        assert!(state.record_clipboard_entry_kind(multi.into(), ClipboardKind::Files));
        assert_eq!(state.clipboard_entry_kind(multi), ClipboardKind::Files);
        assert_eq!(state.clipboard_entry_kind("missing"), ClipboardKind::Text);
    }

    #[test]
    fn format_time_ms_formats_minutes_and_hours() {
        assert_eq!(MediaState::format_time_ms(0), "00:00");
        assert_eq!(MediaState::format_time_ms(59_000), "00:59");
        assert_eq!(MediaState::format_time_ms(65_000), "01:05");
        assert_eq!(MediaState::format_time_ms(3_723_000), "1:02:03");
    }

    #[test]
    fn clipboard_push_deduplicates_and_moves_to_front() {
        let state = AppState::new(Config::default());
        state.push_clipboard_entry("alpha".into());
        state.push_clipboard_entry("beta".into());
        state.push_clipboard_entry("alpha".into());
        assert_eq!(state.clipboard_snapshot(), vec!["alpha", "beta"]);
    }

    #[test]
    fn clipboard_push_caps_history_and_evicts_oldest() {
        let state = AppState::new(Config::default());
        for i in 0..30 {
            state.push_clipboard_entry(format!("entry-{i}"));
        }
        let snap = state.clipboard_snapshot();
        assert_eq!(snap.len(), MAX_CLIPBOARD_HISTORY);
        assert_eq!(snap.first().map(String::as_str), Some("entry-29"));
        assert_eq!(snap.last().map(String::as_str), Some("entry-5"));
    }

    #[test]
    fn clipboard_push_ignores_blank_and_oversized_text() {
        let state = AppState::new(Config::default());
        state.push_clipboard_entry("   \n\t ".into());
        state.push_clipboard_entry("x".repeat(MAX_CLIPBOARD_CHARS + 1));
        assert!(state.clipboard_snapshot().is_empty());

        state.push_clipboard_entry("y".repeat(MAX_CLIPBOARD_CHARS));
        assert_eq!(state.clipboard_snapshot().len(), 1);
    }

    #[test]
    fn clipboard_record_respects_opt_in_limit_and_byte_cap() {
        let state = AppState::new(Config::default());
        assert!(!state.record_clipboard_entry("should-ignore".into()));
        assert!(state.clipboard_snapshot().is_empty());

        let cfg = Config {
            clipboard_history: true,
            clipboard_history_limit: 5,
            ..Config::default()
        };
        state.update_config(cfg);
        for i in 0..8 {
            assert!(state.record_clipboard_entry(format!("clip-{i}")));
        }
        assert_eq!(
            state.clipboard_snapshot(),
            vec!["clip-7", "clip-6", "clip-5", "clip-4", "clip-3"]
        );

        // 3000 x 'ệ' = 3000 chars (<= MAX_CLIPBOARD_CHARS) but 9000 UTF-8 bytes (> MAX_CLIPBOARD_BYTES)
        assert!(!state.record_clipboard_entry("ệ".repeat(3000)));
        assert!(state.record_clipboard_entry("ệ".repeat(2700))); // 8100 bytes <= 8192
    }

    #[test]
    fn window_has_audio_checks_pid_active_mute_and_volume() {
        let sess = |pid: u32, is_active: bool, is_muted: bool, volume: u8| AppAudioSession {
            id: format!("s-{pid}-{is_active}-{is_muted}-{volume}"),
            pid,
            name: "app".into(),
            volume,
            is_muted,
            is_active,
        };
        let sessions = vec![
            sess(100, true, false, 80),
            sess(200, true, true, 80),
            sess(300, false, false, 80),
            sess(400, true, false, 0),
            sess(500, true, true, 50),
            sess(500, true, false, 40),
        ];

        assert!(!window_has_audio(0, &sessions));
        assert!(!window_has_audio(100, &[]));
        assert!(window_has_audio(100, &sessions));
        assert!(!window_has_audio(200, &sessions));
        assert!(!window_has_audio(300, &sessions));
        assert!(!window_has_audio(400, &sessions));
        assert!(window_has_audio(500, &sessions));
        assert!(!window_has_audio(999, &sessions));
    }

    #[test]
    fn pomodoro_state_toggle_tick_switch_and_reset() {
        let mut p = PomodoroState::default();
        assert_eq!(p.phase, PomodoroPhase::Idle);
        assert_eq!(p.display_label(25), "25:00");

        p.toggle(1);
        assert_eq!(p.phase, PomodoroPhase::Work);
        assert!(p.running);
        assert_eq!(p.remaining_secs, 60);

        p.toggle(1);
        assert!(!p.running);
        assert_eq!(p.tick(1, 1), None);

        p.toggle(1);
        p.remaining_secs = 2;
        assert_eq!(p.tick(1, 1), None);
        assert_eq!(p.remaining_secs, 1);
        assert_eq!(p.tick(1, 1), Some(PomodoroPhase::Break));
        assert_eq!(p.completed, 1);
        assert_eq!(p.remaining_secs, 60);

        p.remaining_secs = 1;
        assert_eq!(p.tick(1, 1), Some(PomodoroPhase::Work));
        assert_eq!(p.completed, 1);

        p.reset();
        assert_eq!(p.phase, PomodoroPhase::Idle);
        assert!(!p.running);
        assert_eq!(p.remaining_secs, 0);
    }

    #[test]
    fn custom_pill_sanitize_and_config_defaults() {
        assert_eq!(
            sanitize_custom_pill_text("\n  hello world \nsecond"),
            "hello world"
        );
        let long = "a".repeat(40);
        let sanitized = sanitize_custom_pill_text(&long);
        assert_eq!(sanitized.chars().count(), 32);
        assert!(sanitized.ends_with('…'));

        let mut cfg = Config::default();
        assert!(!cfg.pomodoro.enabled);
        assert!(!cfg.custom_pill.enabled);
        cfg.pomodoro.work_mins = 0;
        cfg.pomodoro.break_mins = 999;
        cfg.custom_pill.interval_secs = 1;
        cfg.custom_pill.label = "  very long label name here  ".into();
        cfg.normalize();
        assert_eq!(cfg.pomodoro.work_mins, 1);
        assert_eq!(cfg.pomodoro.break_mins, 60);
        assert_eq!(cfg.custom_pill.interval_secs, 5);
        assert_eq!(cfg.custom_pill.label.chars().count(), 16);
    }

    #[test]
    fn self_config_mtime_consumes_once_and_ignores_mismatch() {
        let state = AppState::new(Config::default());
        let t1 = std::time::UNIX_EPOCH + std::time::Duration::from_secs(100);
        let t2 = std::time::UNIX_EPOCH + std::time::Duration::from_secs(200);
        state.note_self_config_mtime(Some(t1));
        assert!(!state.consume_self_config_mtime(t2));
        assert!(state.consume_self_config_mtime(t1));
        assert!(!state.consume_self_config_mtime(t1));
    }
}
