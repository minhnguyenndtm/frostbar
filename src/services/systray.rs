use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use systray_util::{StableId, Systray, SystrayEvent, SystrayIcon, SystrayIconAction};
use tokio::sync::mpsc;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{GetWindowThreadProcessId, IsWindow};

use crate::core::state::{AppState, TrayItem, DIRTY_SYSTRAY};
use crate::surface::rgba_to_premul_bgra;

#[derive(Clone)]
pub struct TraySender {
    tx: mpsc::UnboundedSender<(StableId, SystrayIconAction)>,
}

impl TraySender {
    pub fn send(&self, id: StableId, action: SystrayIconAction) {
        let _ = self.tx.send((id, action));
    }
}

pub fn spawn(state: Arc<AppState>) -> TraySender {
    let (tx, mut rx) = mpsc::unbounded_channel::<(StableId, SystrayIconAction)>();
    thread::Builder::new()
        .name("systray".into())
        .spawn(move || {
            let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                return;
            };
            rt.block_on(async move {
                let Ok(mut tray) = Systray::new() else {
                    return;
                };
                let mut prune_tick = tokio::time::interval(Duration::from_secs(2));
                prune_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

                loop {
                    tokio::select! {
                        ev = tray.events() => {
                            let Some(ev) = ev else { break };
                            let changed = match ev {
                                SystrayEvent::IconAdd(icon) | SystrayEvent::IconUpdate(icon) => {
                                    upsert_icon(&state, icon)
                                }
                                SystrayEvent::IconRemove(id) => {
                                    remove_icon(&state, &id)
                                }
                            };
                            if changed {
                                state.notify(DIRTY_SYSTRAY);
                            }
                        }
                        cmd = rx.recv() => {
                            if let Some((id, action)) = cmd {
                                // UI-09: verify target icon HWND+PID before dispatching click.
                                let dead = state.tray.read().ok().is_some_and(|g| {
                                    g.iter().find(|it| it.id == id).is_some_and(|it| {
                                        it.window_handle.is_some_and(|h| !is_valid_tray_hwnd(h, it.owner_pid))
                                    })
                                });
                                if dead || tray.send_action(&id, &action).is_err() {
                                    if let Ok(mut guard) = state.tray.write() {
                                        let before = guard.len();
                                        guard.retain(|it| {
                                            it.id != id
                                                || it.window_handle
                                                    .is_none_or(|h| is_valid_tray_hwnd(h, it.owner_pid))
                                        });
                                        if guard.len() != before {
                                            drop(guard);
                                            state.notify(DIRTY_SYSTRAY);
                                        }
                                    }
                                }
                            } else {
                                break;
                            }
                        }
                        _ = prune_tick.tick() => {
                            let pruned = if let Ok(mut guard) = state.tray.write() {
                                let before = guard.len();
                                guard.retain(|it| {
                                    it.window_handle
                                        .is_none_or(|h| is_valid_tray_hwnd(h, it.owner_pid))
                                });
                                guard.len() != before
                            } else {
                                false
                            };
                            if pruned {
                                state.notify(DIRTY_SYSTRAY);
                            }
                        }
                    }
                }
            });
        })
        .expect("spawn systray thread");

    TraySender { tx }
}

fn hwnd_pid(h: isize) -> u32 {
    if h == 0 {
        return 0;
    }
    let mut pid = 0u32;
    unsafe {
        if GetWindowThreadProcessId(HWND(h as _), Some(&mut pid)) == 0 {
            return 0;
        }
    }
    pid
}

fn is_valid_tray_hwnd(h: isize, expected_pid: u32) -> bool {
    if h == 0 {
        return false;
    }
    if !unsafe { IsWindow(HWND(h as _)).as_bool() } {
        return false;
    }
    expected_pid == 0 || hwnd_pid(h) == expected_pid
}

fn convert_icon(icon: &SystrayIcon) -> Option<TrayItem> {
    if !icon.is_visible {
        return None;
    }
    let owner_pid = if let Some(h) = icon.window_handle {
        if !is_valid_tray_hwnd(h, 0) {
            return None;
        }
        hwnd_pid(h)
    } else {
        0
    };
    let img = icon.icon_image.as_ref()?;
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return None;
    }
    let raw = img.as_raw();
    let mut hasher = DefaultHasher::new();
    raw.hash(&mut hasher);
    let image_hash = hasher.finish();
    let bgra: Arc<[u8]> = Arc::from(rgba_to_premul_bgra(raw));

    Some(TrayItem {
        id_key: icon.stable_id.to_string(),
        id: icon.stable_id.clone(),
        tooltip: icon.tooltip.clone(),
        window_handle: icon.window_handle,
        owner_pid,
        image_hash,
        width: w,
        height: h,
        bgra,
    })
}

fn upsert_icon(state: &AppState, icon: SystrayIcon) -> bool {
    let id = icon.stable_id.clone();
    let Some(item) = convert_icon(&icon) else {
        return remove_icon(state, &id);
    };
    let Ok(mut guard) = state.tray.write() else {
        return false;
    };
    if let Some(existing) = guard.iter_mut().find(|x| x.id == item.id) {
        *existing = item;
    } else {
        guard.push(item);
    }
    true
}

fn remove_icon(state: &AppState, id: &StableId) -> bool {
    let Ok(mut guard) = state.tray.write() else {
        return false;
    };
    let before = guard.len();
    guard.retain(|x| &x.id != id);
    guard.len() != before
}
