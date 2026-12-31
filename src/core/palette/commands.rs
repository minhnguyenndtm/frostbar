use super::{fuzzy_score, PaletteAction, PaletteContext, PaletteEntry, PaletteMode};
use crate::core::i18n::Lang;
use crate::ui::{PopupKind, PowerOp};
use crate::wm::win32::WindowInspectInfo;
use crate::wm::WmCommand;

fn push_command(
    out: &mut Vec<PaletteEntry>,
    term: &str,
    lang: Lang,
    title_en: &str,
    title_vi: &str,
    subtitle: &str,
    action: PaletteAction,
) {
    let title = if lang == Lang::Vi { title_vi } else { title_en };
    let matched = fuzzy_score(term, title).or_else(|| {
        if lang == Lang::Vi {
            // Allow typing English command keywords (e.g. `> theme nord`, `> sticky`) in VI UI.
            fuzzy_score(term, title_en).map(|(score, _)| (score, Vec::new()))
        } else {
            None
        }
    });
    if let Some((score, match_indices)) = matched {
        out.push(PaletteEntry {
            mode: PaletteMode::Commands,
            title: title.to_string(),
            subtitle: subtitle.to_string(),
            badge: "CMD".into(),
            action,
            score,
            match_indices,
        });
    }
}

fn push_inspect_entries(
    out: &mut Vec<PaletteEntry>,
    info: &WindowInspectInfo,
    lang: Lang,
    focused_ws: Option<&str>,
) {
    let copy_title = if lang == Lang::Vi {
        "Sao chép JSON wm.rules"
    } else {
        "Copy wm.rules JSON"
    };
    let compact_rule = info
        .rule_json
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    out.push(PaletteEntry {
        mode: PaletteMode::Commands,
        title: copy_title.into(),
        subtitle: compact_rule,
        badge: "RULE".into(),
        action: PaletteAction::CopyText(info.rule_json.clone()),
        score: i32::MAX,
        match_indices: Vec::new(),
    });
    let proc_opt = (!info.process.trim().is_empty()).then(|| info.process.trim().to_string());
    let class_opt = (!info.class.trim().is_empty()).then(|| info.class.trim().to_string());
    let mut next_score = i32::MAX - 1;
    if proc_opt.is_some() || class_opt.is_some() {
        let matcher = match (proc_opt.as_deref(), class_opt.as_deref()) {
            (Some(p), Some(c)) => format!("{p} · {c}"),
            (Some(p), None) => p.to_string(),
            (None, Some(c)) => c.to_string(),
            (None, None) => unreachable!(),
        };
        let target_base = proc_opt
            .as_deref()
            .or(class_opt.as_deref())
            .unwrap_or_default();
        let subtitle = format!("{matcher} → config.json");
        let base_rule =
            |action: Option<&str>, workspace: Option<&str>| crate::core::config::WindowRule {
                process: proc_opt.clone(),
                class: class_opt.clone(),
                action: action.map(str::to_string),
                workspace: workspace.map(str::to_string),
                ..Default::default()
            };
        out.push(PaletteEntry {
            mode: PaletteMode::Commands,
            title: if lang == Lang::Vi {
                "Thêm rule: Floating"
            } else {
                "Add rule: Floating"
            }
            .into(),
            subtitle: subtitle.clone(),
            badge: "ADD".into(),
            action: PaletteAction::SaveWindowRule {
                rule: base_rule(Some("floating"), None),
                label: format!("{target_base} → floating"),
            },
            score: next_score,
            match_indices: Vec::new(),
        });
        next_score -= 1;
        out.push(PaletteEntry {
            mode: PaletteMode::Commands,
            title: if lang == Lang::Vi {
                "Thêm rule: Ignore"
            } else {
                "Add rule: Ignore"
            }
            .into(),
            subtitle: subtitle.clone(),
            badge: "ADD".into(),
            action: PaletteAction::SaveWindowRule {
                rule: base_rule(Some("ignore"), None),
                label: format!("{target_base} → ignore"),
            },
            score: next_score,
            match_indices: Vec::new(),
        });
        next_score -= 1;
        if let Some(ws) = focused_ws
            .map(str::trim)
            .filter(|w| !w.is_empty() && !crate::wm::tree::is_desk_name(w))
        {
            out.push(PaletteEntry {
                mode: PaletteMode::Commands,
                title: if lang == Lang::Vi {
                    format!("Thêm rule: Gán workspace {ws}")
                } else {
                    format!("Add rule: Workspace {ws}")
                },
                subtitle,
                badge: "ADD".into(),
                action: PaletteAction::SaveWindowRule {
                    rule: base_rule(None, Some(ws)),
                    label: format!("{target_base} → ws {ws}"),
                },
                score: next_score,
                match_indices: Vec::new(),
            });
            next_score -= 1;
        }
    }
    out.push(PaletteEntry {
        mode: PaletteMode::Commands,
        title: format!("Process: {} (PID {})", info.process, info.pid),
        subtitle: format!("Class: {}", info.class),
        badge: "PROC".into(),
        action: PaletteAction::CopyText(info.process.clone()),
        score: next_score,
        match_indices: Vec::new(),
    });
    let title_text = if info.title.is_empty() {
        "(empty)".to_string()
    } else {
        info.title.clone()
    };
    out.push(PaletteEntry {
        mode: PaletteMode::Commands,
        title: format!("Title: {title_text}"),
        subtitle: format!("HWND: 0x{:X} · Owner: 0x{:X}", info.hwnd, info.owner_hwnd),
        badge: "TITLE".into(),
        action: PaletteAction::CopyText(info.title.clone()),
        score: next_score - 1,
        match_indices: Vec::new(),
    });
    let min_str = match info.min_size {
        Some((mw, mh)) => format!("{mw}x{mh}"),
        None => "none".into(),
    };
    let geom = format!(
        "{},{} {}x{} · Min: {}",
        info.rect[0], info.rect[1], info.rect[2], info.rect[3], min_str
    );
    out.push(PaletteEntry {
        mode: PaletteMode::Commands,
        title: format!("Rect: {geom}"),
        subtitle: format!(
            "Style: 0x{:08X} · ExStyle: 0x{:08X}",
            info.style, info.ex_style
        ),
        badge: "GEOM".into(),
        action: PaletteAction::CopyText(geom),
        score: next_score - 2,
        match_indices: Vec::new(),
    });
}

/// Appends matching command entries; returns `true` when inspect mode produced the final list.
pub(super) fn push_commands(
    out: &mut Vec<PaletteEntry>,
    mode: PaletteMode,
    term: &str,
    lang: Lang,
    ctx: &PaletteContext<'_>,
) -> bool {
    let s = crate::core::i18n::strings(lang);
    let mut prefix_chars = term.chars();
    let prefix: String = prefix_chars.by_ref().take(7).collect();
    if prefix.eq_ignore_ascii_case("rename ") {
        let target = prefix_chars.as_str().trim();
        if !target.is_empty() {
            let label: String = target.chars().take(24).collect();
            out.push(PaletteEntry {
                mode: PaletteMode::Commands,
                title: format!("{}: {label}", s.palette_rename_workspace),
                subtitle: "rename-workspace".into(),
                badge: "CMD".into(),
                action: PaletteAction::RenameWorkspace(Some(label)),
                score: i32::MAX,
                match_indices: Vec::new(),
            });
        }
    }
    let mut op_chars = term.chars();
    let op_prefix: String = op_chars.by_ref().take(8).collect();
    if op_prefix.eq_ignore_ascii_case("opacity ") {
        let arg = op_chars.as_str().trim();
        if let Some(cmd) = WmCommand::parse(&format!("opacity {arg}")) {
            let title = if lang == Lang::Vi {
                format!("Đặt độ mờ cửa sổ: {arg}")
            } else {
                format!("Set window opacity: {arg}")
            };
            out.push(PaletteEntry {
                mode: PaletteMode::Commands,
                title,
                subtitle: format!("opacity {arg}"),
                badge: "CMD".into(),
                action: PaletteAction::WmCmd(cmd),
                score: i32::MAX,
                match_indices: Vec::new(),
            });
        }
    }
    let mut br_chars = term.chars();
    let br_prefix: String = br_chars.by_ref().take(11).collect();
    if br_prefix.eq_ignore_ascii_case("brightness ") {
        let arg = br_chars.as_str().trim();
        if let Some(cmd) = WmCommand::parse(&format!("brightness {arg}")) {
            let title = if lang == Lang::Vi {
                format!("Đặt độ sáng màn hình: {arg}")
            } else {
                format!("Set display brightness: {arg}")
            };
            out.push(PaletteEntry {
                mode: PaletteMode::Commands,
                title,
                subtitle: format!("brightness {arg}"),
                badge: "CMD".into(),
                action: PaletteAction::WmCmd(cmd),
                score: i32::MAX,
                match_indices: Vec::new(),
            });
        }
    }
    let mut vol_chars = term.chars();
    let vol_prefix: String = vol_chars.by_ref().take(7).collect();
    if vol_prefix.eq_ignore_ascii_case("volume ") {
        let arg = vol_chars.as_str().trim();
        if let Some(cmd) = WmCommand::parse(&format!("volume {arg}")) {
            let title = if lang == Lang::Vi {
                format!("Đặt âm lượng: {arg}")
            } else {
                format!("Set audio volume: {arg}")
            };
            out.push(PaletteEntry {
                mode: PaletteMode::Commands,
                title,
                subtitle: format!("volume {arg}"),
                badge: "CMD".into(),
                action: PaletteAction::WmCmd(cmd),
                score: i32::MAX,
                match_indices: Vec::new(),
            });
        }
    }
    let mut sl_chars = term.chars();
    let sl_prefix: String = sl_chars.by_ref().take(12).collect();
    if sl_prefix.eq_ignore_ascii_case("save-layout ") {
        if let Some(name) = crate::wm::session::validate_layout_name(sl_chars.as_str()) {
            let title = if lang == Lang::Vi {
                format!("Lưu bố cục: {name}")
            } else {
                format!("Save layout: {name}")
            };
            out.push(PaletteEntry {
                mode: PaletteMode::Commands,
                title,
                subtitle: format!("save-layout {name}"),
                badge: "CMD".into(),
                action: PaletteAction::WmCmd(WmCommand::SaveLayout(name)),
                score: i32::MAX,
                match_indices: Vec::new(),
            });
        }
    }
    let mut ll_chars = term.chars();
    let ll_prefix: String = ll_chars.by_ref().take(12).collect();
    if ll_prefix.eq_ignore_ascii_case("load-layout ") {
        if let Some(name) = crate::wm::session::validate_layout_name(ll_chars.as_str()) {
            let title = if lang == Lang::Vi {
                format!("Tải bố cục: {name}")
            } else {
                format!("Load layout: {name}")
            };
            out.push(PaletteEntry {
                mode: PaletteMode::Commands,
                title,
                subtitle: format!("load-layout {name}"),
                badge: "CMD".into(),
                action: PaletteAction::WmCmd(WmCommand::LoadLayout(name)),
                score: i32::MAX,
                match_indices: Vec::new(),
            });
        }
    }
    push_command(
        out,
        term,
        lang,
        "Toggle fullscreen",
        "Toàn màn hình",
        "toggle-fullscreen",
        PaletteAction::WmCmd(WmCommand::ToggleFullscreen),
    );
    push_command(
        out,
        term,
        lang,
        "Float centered",
        "Cửa sổ nổi giữa",
        "toggle-floating --centered",
        PaletteAction::WmCmd(WmCommand::ToggleFloating { centered: true }),
    );
    push_command(
        out,
        term,
        lang,
        "Tile window",
        "Chia cửa sổ",
        "toggle-tiling",
        PaletteAction::WmCmd(WmCommand::SetTiling),
    );
    push_command(
        out,
        term,
        lang,
        "Toggle tiling direction",
        "Đổi hướng chia",
        "toggle-tiling-direction",
        PaletteAction::WmCmd(WmCommand::ToggleTilingDir),
    );
    push_command(
        out,
        term,
        lang,
        "Toggle minimize",
        "Thu nhỏ / khôi phục",
        "toggle-minimized",
        PaletteAction::WmCmd(WmCommand::ToggleMinimized),
    );
    push_command(
        out,
        term,
        lang,
        "Toggle Sticky / Pin Window",
        "Ghim cửa sổ xuyên Workspace",
        "Alt+Shift+Y",
        PaletteAction::WmCmd(WmCommand::ToggleSticky),
    );
    push_command(
        out,
        term,
        lang,
        "Toggle window opacity (85% / 100%)",
        "Đổi độ mờ cửa sổ (85% / 100%)",
        "Alt+Shift+O · opacity toggle",
        PaletteAction::WmCmd(WmCommand::ToggleOpacity),
    );
    push_command(
        out,
        term,
        lang,
        "Opacity +10%",
        "Tăng độ rõ (+10%)",
        "opacity +10",
        PaletteAction::WmCmd(WmCommand::AdjustOpacity(10)),
    );
    push_command(
        out,
        term,
        lang,
        "Opacity -10%",
        "Giảm độ rõ (-10%)",
        "opacity -10",
        PaletteAction::WmCmd(WmCommand::AdjustOpacity(-10)),
    );
    push_command(
        out,
        term,
        lang,
        "Opacity 75%",
        "Độ mờ 75%",
        "opacity 75",
        PaletteAction::WmCmd(WmCommand::SetOpacity(75)),
    );
    push_command(
        out,
        term,
        lang,
        "Opacity 100%",
        "Độ mờ 100% (rõ hoàn toàn)",
        "opacity 100",
        PaletteAction::WmCmd(WmCommand::SetOpacity(100)),
    );
    push_command(
        out,
        term,
        lang,
        "Toggle topmost",
        "Bật/tắt luôn ở trên cùng (topmost)",
        "Alt+Shift+I · always-on-top · toggle-topmost",
        PaletteAction::WmCmd(WmCommand::ToggleTopmost),
    );
    push_command(
        out,
        term,
        lang,
        "Close window",
        "Đóng cửa sổ",
        "close",
        PaletteAction::WmCmd(WmCommand::CloseFocused),
    );
    push_command(
        out,
        term,
        lang,
        "Cycle focus",
        "Xoay focus",
        "wm-cycle-focus",
        PaletteAction::WmCmd(WmCommand::CycleFocus),
    );
    push_command(
        out,
        term,
        lang,
        "Pause tiling",
        "Tạm dừng tiling",
        "wm-toggle-pause",
        PaletteAction::WmCmd(WmCommand::TogglePause),
    );
    push_command(
        out,
        term,
        lang,
        "Toggle scratchpad",
        "Ẩn hiện scratchpad",
        "toggle-scratchpad",
        PaletteAction::WmCmd(WmCommand::ToggleScratchpad),
    );
    push_command(
        out,
        term,
        lang,
        "Move to scratchpad",
        "Đưa vào scratchpad",
        "move-to-scratchpad",
        PaletteAction::WmCmd(WmCommand::MoveToScratchpad),
    );
    push_command(
        out,
        term,
        lang,
        "Cycle layout",
        "Đổi kiểu bố cục",
        "cycle-layout",
        PaletteAction::WmCmd(WmCommand::CycleLayout),
    );
    push_command(
        out,
        term,
        lang,
        "Layout: BSP",
        "Bố cục: BSP",
        "set-layout bsp",
        PaletteAction::WmCmd(WmCommand::SetLayout("bsp".into())),
    );
    push_command(
        out,
        term,
        lang,
        "Layout: Master-Stack",
        "Bố cục: Cửa sổ chính",
        "set-layout master",
        PaletteAction::WmCmd(WmCommand::SetLayout("master".into())),
    );
    push_command(
        out,
        term,
        lang,
        "Layout: Grid",
        "Bố cục: Lưới",
        "set-layout grid",
        PaletteAction::WmCmd(WmCommand::SetLayout("grid".into())),
    );
    push_command(
        out,
        term,
        lang,
        "Layout: Monocle",
        "Bố cục: Đơn cửa sổ",
        "set-layout monocle",
        PaletteAction::WmCmd(WmCommand::SetLayout("monocle".into())),
    );
    push_command(
        out,
        term,
        lang,
        "Swap master",
        "Đổi cửa sổ chính",
        "swap-master",
        PaletteAction::WmCmd(WmCommand::SwapMaster),
    );
    push_command(
        out,
        term,
        lang,
        "Focus urgent workspace",
        "Tới workspace khẩn cấp",
        "focus --urgent-workspace",
        PaletteAction::WmCmd(WmCommand::FocusUrgentWorkspace),
    );
    for (en, vi, sub, aliases, cmd_alias, cmd) in [
        (
            "Monitor: Focus next",
            "Màn hình: Tới màn kế",
            "focus-monitor next · man hinh",
            &["man hinh ke"][..],
            None,
            WmCommand::FocusMonitor { next: true },
        ),
        (
            "Monitor: Focus prev",
            "Màn hình: Tới màn trước",
            "focus-monitor prev · man hinh",
            &["man hinh truoc"][..],
            None,
            WmCommand::FocusMonitor { next: false },
        ),
        (
            "Monitor: Move window next",
            "Màn hình: Chuyển cửa sổ kế",
            "move-to-monitor next · man hinh",
            &["man hinh ke"][..],
            None,
            WmCommand::MoveToMonitor {
                next: true,
                follow: true,
            },
        ),
        (
            "Monitor: Move window prev",
            "Màn hình: Chuyển cửa sổ trước",
            "move-to-monitor prev · man hinh",
            &["man hinh truoc"][..],
            None,
            WmCommand::MoveToMonitor {
                next: false,
                follow: true,
            },
        ),
        (
            "Monitor: Swap active workspaces",
            "Màn hình: Hoán đổi workspace đang mở",
            "swap-monitors · man hinh · hoan doi",
            &["hoan doi man hinh"][..],
            Some("swap-monitors"),
            WmCommand::SwapMonitorWorkspaces { next: true },
        ),
        (
            "Monitor: Move workspace next",
            "Màn hình: Chuyển workspace sang màn kế",
            "move-workspace-to-monitor next · man hinh",
            &["chuyen workspace man ke", "man hinh ke"][..],
            Some("move-workspace-to-monitor next"),
            WmCommand::MoveWorkspaceToMonitor { next: true },
        ),
        (
            "Monitor: Move workspace prev",
            "Màn hình: Chuyển workspace sang màn trước",
            "move-workspace-to-monitor prev · man hinh",
            &["chuyen workspace man truoc", "man hinh truoc"][..],
            Some("move-workspace-to-monitor prev"),
            WmCommand::MoveWorkspaceToMonitor { next: false },
        ),
    ] {
        let before = out.len();
        push_command(
            out,
            term,
            lang,
            en,
            vi,
            sub,
            PaletteAction::WmCmd(cmd.clone()),
        );
        if out.len() == before {
            let alias_match = aliases
                .iter()
                .copied()
                .chain(cmd_alias.filter(|_| mode == PaletteMode::Commands))
                .find_map(|a| fuzzy_score(term, a));
            if let Some((score, _)) = alias_match {
                out.push(PaletteEntry {
                    mode: PaletteMode::Commands,
                    title: if lang == Lang::Vi { vi } else { en }.to_string(),
                    subtitle: sub.to_string(),
                    badge: "CMD".into(),
                    action: PaletteAction::WmCmd(cmd),
                    score,
                    match_indices: Vec::new(),
                });
            }
        }
    }
    push_command(
        out,
        term,
        lang,
        "Balance tree",
        "Cân bằng bố cục",
        "balance-tree",
        PaletteAction::WmCmd(WmCommand::BalanceTree),
    );
    push_command(
        out,
        term,
        lang,
        "Save layout (default)",
        "Lưu bố cục (default)",
        "save-layout default · save-layout <name>",
        PaletteAction::WmCmd(WmCommand::SaveLayout("default".into())),
    );
    push_command(
        out,
        term,
        lang,
        "Load layout (default)",
        "Tải bố cục (default)",
        "load-layout default · load-layout <name>",
        PaletteAction::WmCmd(WmCommand::LoadLayout("default".into())),
    );
    push_command(
        out,
        term,
        lang,
        "Reload config",
        "Nạp lại cấu hình",
        "wm-reload-config",
        PaletteAction::WmCmd(WmCommand::ReloadConfig),
    );
    push_command(
        out,
        term,
        lang,
        "Open wallpapers",
        "Mở hình nền",
        "open-wallpapers",
        PaletteAction::WmCmd(WmCommand::OpenWallpapers),
    );
    push_command(
        out,
        term,
        lang,
        "Merge mode",
        "Chế độ nhập/tách nhánh",
        "wm-enable-binding-mode --name merge",
        PaletteAction::WmCmd(WmCommand::EnableBindingMode("merge".into())),
    );
    push_command(
        out,
        term,
        lang,
        "Resize mode",
        "Chế độ chỉnh cỡ",
        "wm-enable-binding-mode --name resize",
        PaletteAction::WmCmd(WmCommand::EnableBindingMode("resize".into())),
    );
    push_command(
        out,
        term,
        lang,
        "Toggle desktop",
        "Ẩn hiện desktop",
        "toggle-desktop",
        PaletteAction::WmCmd(WmCommand::ToggleDesktop),
    );
    push_command(
        out,
        term,
        lang,
        "Terminal",
        "Terminal",
        "terminal",
        PaletteAction::WmCmd(WmCommand::ShellExec("__TERMINAL__".into())),
    );
    push_command(
        out,
        term,
        lang,
        "Calendar",
        "Lịch",
        "calendar",
        PaletteAction::OpenPopup(PopupKind::Calendar),
    );
    push_command(
        out,
        term,
        lang,
        "Control center",
        "Trung tâm điều khiển",
        "control",
        PaletteAction::OpenPopup(PopupKind::Control),
    );
    push_command(
        out,
        term,
        lang,
        "System menu",
        "Menu hệ thống",
        "system",
        PaletteAction::OpenPopup(PopupKind::System),
    );
    let before_media = out.len();
    push_command(
        out,
        term,
        lang,
        "Open Media",
        "Mở Trình phát nhạc",
        "open-media · media player · trinh phat nhac · nhac",
        PaletteAction::OpenPopup(PopupKind::Media),
    );
    if out.len() == before_media {
        if let Some((score, _)) = ["open-media", "media player", "trinh phat nhac", "nhac"]
            .into_iter()
            .find_map(|a| fuzzy_score(term, a))
        {
            let title = if lang == Lang::Vi {
                "Mở Trình phát nhạc"
            } else {
                "Open Media"
            };
            out.push(PaletteEntry {
                mode: PaletteMode::Commands,
                title: title.to_string(),
                subtitle: "open-media · media player · trinh phat nhac · nhac".to_string(),
                badge: "CMD".into(),
                action: PaletteAction::OpenPopup(PopupKind::Media),
                score,
                match_indices: Vec::new(),
            });
        }
    }
    push_command(
        out,
        term,
        lang,
        "Wallpaper picker",
        "Chọn hình nền",
        "wallpapers",
        PaletteAction::OpenPopup(PopupKind::Wallpapers),
    );
    push_command(
        out,
        term,
        lang,
        "Keybind Cheatsheet",
        "Bảng phím tắt",
        "Alt+/ · open-cheatsheet",
        PaletteAction::OpenPopup(PopupKind::Cheatsheet),
    );
    push_command(
        out,
        term,
        lang,
        "Quick Settings",
        "Cài đặt nhanh",
        "Alt+, · open-quick-settings · cai dat",
        PaletteAction::OpenPopup(PopupKind::Settings),
    );
    let before_notes = out.len();
    push_command(
        out,
        term,
        lang,
        "Quick Notes",
        "Ghi chú nhanh",
        "Alt+N · open-notes · ghi chu",
        PaletteAction::OpenPopup(PopupKind::Notes),
    );
    if out.len() == before_notes {
        if let Some((score, _)) = fuzzy_score(term, "ghi chu") {
            let title = if lang == Lang::Vi {
                "Ghi chú nhanh"
            } else {
                "Quick Notes"
            };
            out.push(PaletteEntry {
                mode: PaletteMode::Commands,
                title: title.to_string(),
                subtitle: "Alt+N · open-notes · ghi chu".to_string(),
                badge: "CMD".into(),
                action: PaletteAction::OpenPopup(PopupKind::Notes),
                score,
                match_indices: Vec::new(),
            });
        }
    }
    let before_overview = out.len();
    push_command(
        out,
        term,
        lang,
        "Workspace Overview",
        "Tổng quan workspace",
        "Alt+Shift+Tab · open-overview · tong quan",
        PaletteAction::OpenPopup(PopupKind::Overview),
    );
    if out.len() == before_overview {
        if let Some((score, _)) = fuzzy_score(term, "tong quan") {
            let title = if lang == Lang::Vi {
                "Tổng quan workspace"
            } else {
                "Workspace Overview"
            };
            out.push(PaletteEntry {
                mode: PaletteMode::Commands,
                title: title.to_string(),
                subtitle: "Alt+Shift+Tab · open-overview · tong quan".to_string(),
                badge: "CMD".into(),
                action: PaletteAction::OpenPopup(PopupKind::Overview),
                score,
                match_indices: Vec::new(),
            });
        }
    }
    push_command(
        out,
        term,
        lang,
        "Window: Live Switcher",
        "Cửa sổ: Chuyển cửa sổ (Xem trước)",
        "open-switcher · alt tab · preview",
        PaletteAction::WmCmd(WmCommand::OpenSwitcher),
    );
    let before_clip = out.len();
    push_command(
        out,
        term,
        lang,
        "Clipboard History",
        "Lịch sử clipboard",
        "Alt+Shift+V · open-clipboard · bo nho tam",
        PaletteAction::OpenPopup(PopupKind::Clipboard),
    );
    if out.len() == before_clip {
        if let Some((score, _)) = fuzzy_score(term, "bo nho tam") {
            let title = if lang == Lang::Vi {
                "Lịch sử clipboard"
            } else {
                "Clipboard History"
            };
            out.push(PaletteEntry {
                mode: PaletteMode::Commands,
                title: title.to_string(),
                subtitle: "Alt+Shift+V · open-clipboard · bo nho tam".to_string(),
                badge: "CMD".into(),
                action: PaletteAction::OpenPopup(PopupKind::Clipboard),
                score,
                match_indices: Vec::new(),
            });
        }
    }
    for (title_en, title_vi, subtitle, rgb) in [
        (
            "Pick color at cursor (#RRGGBB)",
            "Lấy màu tại con trỏ (#RRGGBB)",
            "Alt+Shift+C · pick-color · lay mau",
            false,
        ),
        (
            "Pick color at cursor (rgb)",
            "Lấy màu tại con trỏ (rgb)",
            "pick-color --rgb · lay mau",
            true,
        ),
    ] {
        let before = out.len();
        push_command(
            out,
            term,
            lang,
            title_en,
            title_vi,
            subtitle,
            PaletteAction::WmCmd(WmCommand::PickColor { rgb }),
        );
        if out.len() == before {
            let alias = fuzzy_score(term, "lay mau").or_else(|| fuzzy_score(term, "eyedropper"));
            if let Some((score, _)) = alias {
                let title = if lang == Lang::Vi { title_vi } else { title_en };
                out.push(PaletteEntry {
                    mode: PaletteMode::Commands,
                    title: title.to_string(),
                    subtitle: subtitle.to_string(),
                    badge: "CMD".into(),
                    action: PaletteAction::WmCmd(WmCommand::PickColor { rgb }),
                    score,
                    match_indices: Vec::new(),
                });
            }
        }
    }
    push_command(
        out,
        term,
        lang,
        "Theme: Frost",
        "Giao diện: Frost",
        "theme",
        PaletteAction::SetTheme("frost".into()),
    );
    push_command(
        out,
        term,
        lang,
        "Theme: Catppuccin",
        "Giao diện: Catppuccin",
        "theme",
        PaletteAction::SetTheme("catppuccin".into()),
    );
    push_command(
        out,
        term,
        lang,
        "Theme: Nord",
        "Giao diện: Nord",
        "theme",
        PaletteAction::SetTheme("nord".into()),
    );
    push_command(
        out,
        term,
        lang,
        "Theme: Gruvbox",
        "Giao diện: Gruvbox",
        "theme",
        PaletteAction::SetTheme("gruvbox".into()),
    );
    push_command(
        out,
        term,
        lang,
        "Theme: Wallpaper Auto",
        "Giao diện: Tự động theo hình nền",
        "theme",
        PaletteAction::SetTheme("wallpaper".into()),
    );
    push_command(
        out,
        term,
        lang,
        "Theme: Liquid Glass (Apple)",
        "Giao diện: Liquid Glass (Apple)",
        "theme liquid-glass",
        PaletteAction::SetTheme("liquid-glass".into()),
    );
    push_command(
        out,
        term,
        lang,
        "Glass: Regular",
        "Kính: Regular (Tiêu chuẩn)",
        "glass-variant regular",
        PaletteAction::SetGlassVariant("regular".into()),
    );
    push_command(
        out,
        term,
        lang,
        "Glass: Clear",
        "Kính: Clear (Trong vắt)",
        "glass-variant clear",
        PaletteAction::SetGlassVariant("clear".into()),
    );
    push_command(
        out,
        term,
        lang,
        "Glass: Tinted",
        "Kính: Tinted (Tương phản cao)",
        "glass-variant tinted",
        PaletteAction::SetGlassVariant("tinted".into()),
    );
    push_command(
        out,
        term,
        lang,
        "Glass Tone: Auto",
        "Tông kính: Tự động (Auto)",
        "glass-appearance auto",
        PaletteAction::SetGlassAppearance("auto".into()),
    );
    push_command(
        out,
        term,
        lang,
        "Glass Tone: Light",
        "Tông kính: Sáng (Light)",
        "glass-appearance light",
        PaletteAction::SetGlassAppearance("light".into()),
    );
    push_command(
        out,
        term,
        lang,
        "Glass Tone: Dark",
        "Tông kính: Tối (Dark)",
        "glass-appearance dark",
        PaletteAction::SetGlassAppearance("dark".into()),
    );
    let lower_term = term.to_lowercase();
    if mode == PaletteMode::Commands
        && (lower_term == "inspect"
            || lower_term.starts_with("inspect ")
            || lower_term == "kiểm tra")
    {
        if let Some(info) = ctx.inspect {
            push_inspect_entries(out, info, lang, ctx.focused_workspace);
        } else {
            out.push(PaletteEntry {
                mode: PaletteMode::Commands,
                title: if lang == Lang::Vi {
                    "Không có cửa sổ đang focus để kiểm tra"
                } else {
                    "No focused window to inspect"
                }
                .into(),
                subtitle: "inspect".into(),
                badge: "INFO".into(),
                action: PaletteAction::CopyText(String::new()),
                score: i32::MAX,
                match_indices: Vec::new(),
            });
        }
        return true;
    }
    if let Some(info) = ctx.inspect {
        push_command(
            out,
            term,
            lang,
            &format!("Inspect window ({})", info.process),
            &format!("Kiểm tra cửa sổ ({})", info.process),
            "inspect · Enter to copy wm.rules JSON",
            PaletteAction::CopyText(info.rule_json.clone()),
        );
    }
    let cfg_before = out.len();
    push_command(
        out,
        term,
        lang,
        "Open config.json",
        "Mở file cấu hình config.json",
        "open-config · config",
        PaletteAction::OpenConfig,
    );
    if out.len() == cfg_before {
        if let Some((score, _)) = ["open-config", "cau hinh"]
            .iter()
            .find_map(|a| fuzzy_score(term, a))
        {
            out.push(PaletteEntry {
                mode: PaletteMode::Commands,
                title: if lang == Lang::Vi {
                    "Mở file cấu hình config.json"
                } else {
                    "Open config.json"
                }
                .into(),
                subtitle: "open-config · config".into(),
                badge: "CMD".into(),
                action: PaletteAction::OpenConfig,
                score,
                match_indices: Vec::new(),
            });
        }
    }
    let diag_before = out.len();
    push_command(
        out,
        term,
        lang,
        "Copy Diagnostics",
        "Chép báo cáo chẩn đoán",
        "diagnostics · debug · info · chan doan · system info",
        PaletteAction::CopyDiagnostics,
    );
    if out.len() == diag_before {
        if let Some((score, _)) = ["diagnostics", "debug", "chan doan", "system info"]
            .iter()
            .find_map(|a| fuzzy_score(term, a))
        {
            out.push(PaletteEntry {
                mode: PaletteMode::Commands,
                title: if lang == Lang::Vi {
                    "Chép báo cáo chẩn đoán"
                } else {
                    "Copy Diagnostics"
                }
                .into(),
                subtitle: "diagnostics · debug · info · chan doan · system info".into(),
                badge: "CMD".into(),
                action: PaletteAction::CopyDiagnostics,
                score,
                match_indices: Vec::new(),
            });
        }
    }
    let clear_all = lower_term.contains("all");
    push_command(
        out,
        term,
        lang,
        if clear_all {
            "Clipboard clear all (including pinned)"
        } else {
            "Clipboard clear history"
        },
        if clear_all {
            "Xóa toàn bộ clipboard (gồm mục đã ghim)"
        } else {
            "Xóa lịch sử clipboard"
        },
        if clear_all {
            "clipboard clear all"
        } else {
            "clipboard clear"
        },
        PaletteAction::ClearClipboard {
            include_pinned: clear_all,
        },
    );
    // Quick Actions: Audio cycle / mute & outputs (`> audio ...`, `> mute`)
    for (title_en, title_vi, subtitle, alias, cmd) in [
        (
            "Audio: Next output",
            "Âm thanh: Đổi loa kế",
            "audio-next-output · doi loa",
            "doi loa",
            WmCommand::CycleAudioOutput,
        ),
        (
            "Audio: Toggle mute",
            "Âm thanh: Tắt/bật tiếng",
            "audio-toggle-mute · tat tieng",
            "tat tieng",
            WmCommand::ToggleMute,
        ),
        (
            "Audio: Toggle mic mute",
            "Âm thanh: Tắt/bật micro",
            "audio-toggle-mic-mute · tat mic",
            "tat mic",
            WmCommand::ToggleMicMute,
        ),
    ] {
        let before = out.len();
        push_command(
            out,
            term,
            lang,
            title_en,
            title_vi,
            subtitle,
            PaletteAction::WmCmd(cmd.clone()),
        );
        if out.len() == before {
            if let Some((score, _)) = fuzzy_score(term, alias) {
                let title = if lang == Lang::Vi { title_vi } else { title_en };
                out.push(PaletteEntry {
                    mode: PaletteMode::Commands,
                    title: title.to_string(),
                    subtitle: subtitle.to_string(),
                    badge: "CMD".into(),
                    action: PaletteAction::WmCmd(cmd),
                    score,
                    match_indices: Vec::new(),
                });
            }
        }
    }
    // Quick Actions: Master audio volume (`> volume <val>`, `> am luong`)
    for (title_en, title_vi, subtitle, cmd) in [
        (
            "Volume +10%",
            "Âm lượng +10%",
            "volume +10 · am luong",
            WmCommand::AdjustVolume(10),
        ),
        (
            "Volume -10%",
            "Âm lượng -10%",
            "volume -10 · am luong",
            WmCommand::AdjustVolume(-10),
        ),
        (
            "Volume 50%",
            "Âm lượng 50%",
            "volume 50 · am luong",
            WmCommand::SetVolume(50),
        ),
        (
            "Volume 100%",
            "Âm lượng 100%",
            "volume 100 · am luong",
            WmCommand::SetVolume(100),
        ),
    ] {
        let before = out.len();
        push_command(
            out,
            term,
            lang,
            title_en,
            title_vi,
            subtitle,
            PaletteAction::WmCmd(cmd.clone()),
        );
        if out.len() == before {
            if let Some((score, _)) = fuzzy_score(term, "am luong") {
                let title = if lang == Lang::Vi { title_vi } else { title_en };
                out.push(PaletteEntry {
                    mode: PaletteMode::Commands,
                    title: title.to_string(),
                    subtitle: subtitle.to_string(),
                    badge: "CMD".into(),
                    action: PaletteAction::WmCmd(cmd),
                    score,
                    match_indices: Vec::new(),
                });
            }
        }
    }
    // Quick Actions: Display brightness (`> brightness <val>`, `> do sang`)
    for (title_en, title_vi, subtitle, cmd) in [
        (
            "Brightness +10%",
            "Độ sáng +10%",
            "brightness +10 · do sang",
            WmCommand::AdjustBrightness(10),
        ),
        (
            "Brightness -10%",
            "Độ sáng -10%",
            "brightness -10 · do sang",
            WmCommand::AdjustBrightness(-10),
        ),
        (
            "Brightness 50%",
            "Độ sáng 50%",
            "brightness 50 · do sang",
            WmCommand::SetBrightness(50),
        ),
        (
            "Brightness 100%",
            "Độ sáng 100%",
            "brightness 100 · do sang",
            WmCommand::SetBrightness(100),
        ),
    ] {
        let before = out.len();
        push_command(
            out,
            term,
            lang,
            title_en,
            title_vi,
            subtitle,
            PaletteAction::WmCmd(cmd.clone()),
        );
        if out.len() == before {
            if let Some((score, _)) = fuzzy_score(term, "do sang") {
                let title = if lang == Lang::Vi { title_vi } else { title_en };
                out.push(PaletteEntry {
                    mode: PaletteMode::Commands,
                    title: title.to_string(),
                    subtitle: subtitle.to_string(),
                    badge: "CMD".into(),
                    action: PaletteAction::WmCmd(cmd),
                    score,
                    match_indices: Vec::new(),
                });
            }
        }
    }
    // Quick Actions: Media playback (`> media`, `> play`, `> next`, `> prev`)
    for (title_en, title_vi, subtitle, aliases, cmd) in [
        (
            "Media: Play/Pause",
            "Nhạc: Phát/Tạm dừng",
            "media-toggle · play · pause",
            &["play", "pause", "phat nhac"][..],
            WmCommand::MediaToggle,
        ),
        (
            "Media: Next track",
            "Nhạc: Bài tiếp",
            "media-next · next track · bai tiep",
            &["next track", "bai tiep"][..],
            WmCommand::MediaNext,
        ),
        (
            "Media: Previous track",
            "Nhạc: Bài trước",
            "media-prev · prev track · bai truoc",
            &["prev track", "bai truoc"][..],
            WmCommand::MediaPrev,
        ),
    ] {
        let before = out.len();
        push_command(
            out,
            term,
            lang,
            title_en,
            title_vi,
            subtitle,
            PaletteAction::WmCmd(cmd.clone()),
        );
        if out.len() == before {
            if let Some((score, _)) = aliases.iter().find_map(|a| fuzzy_score(term, a)) {
                let title = if lang == Lang::Vi { title_vi } else { title_en };
                out.push(PaletteEntry {
                    mode: PaletteMode::Commands,
                    title: title.to_string(),
                    subtitle: subtitle.to_string(),
                    badge: "CMD".into(),
                    action: PaletteAction::WmCmd(cmd),
                    score,
                    match_indices: Vec::new(),
                });
            }
        }
    }
    // Quick Actions: System toggles (`> toggle-caffeine`, `> dnd`, `> bluetooth`, `> toggle-theme`, `> screenshot`)
    for (title_en, title_vi, subtitle, aliases, cmd) in [
        (
            "System: Toggle Caffeine",
            "Hệ thống: Giữ màn hình sáng",
            "toggle-caffeine · keep awake · giu sang",
            &["toggle-caffeine", "keep awake", "giu sang"][..],
            WmCommand::ToggleCaffeine,
        ),
        (
            "System: Toggle Do Not Disturb",
            "Hệ thống: Không làm phiền",
            "toggle-dnd · dnd · khong lam phien",
            &["toggle-dnd", "dnd", "khong lam phien"][..],
            WmCommand::ToggleDnd,
        ),
        (
            "System: Toggle Bluetooth",
            "Hệ thống: Bật/tắt Bluetooth",
            "toggle-bluetooth · bluetooth",
            &["toggle-bluetooth", "bluetooth"][..],
            WmCommand::ToggleBluetooth,
        ),
        (
            "System: Toggle Dark/Light",
            "Hệ thống: Chuyển Sáng/Tối",
            "toggle-theme · dark mode · sang toi",
            &["toggle-theme", "dark mode", "light mode", "sang toi"][..],
            WmCommand::ToggleTheme,
        ),
        (
            "System: Screenshot",
            "Hệ thống: Chụp màn hình",
            "screenshot · snip · chup man hinh",
            &["screenshot", "snip", "chup man hinh"][..],
            WmCommand::Screenshot,
        ),
        (
            "System: Notifications",
            "Hệ thống: Thông báo",
            "open-notifications · action center · thong bao",
            &[
                "open-notifications",
                "notifications",
                "action center",
                "thong bao",
            ][..],
            WmCommand::OpenNotifications,
        ),
        (
            "System: Settings",
            "Hệ thống: Cài đặt",
            "open-settings · windows settings · cai dat",
            &["open-settings", "settings", "windows settings", "cai dat"][..],
            WmCommand::OpenSettings,
        ),
        (
            "System: Next power plan",
            "Hệ thống: Đổi chế độ pin",
            "power-plan-next · power next · doi che do pin",
            &[
                "power-plan-next",
                "power next",
                "cycle power",
                "doi che do pin",
                "che do nguon",
            ][..],
            WmCommand::CyclePowerPlan,
        ),
        (
            "Wallpaper: Next",
            "Hình nền: Kế tiếp",
            "wallpaper-next · wallpaper next · doi hinh nen",
            &[
                "wallpaper-next",
                "wallpaper next",
                "next wallpaper",
                "doi hinh nen",
                "hinh nen ke tiep",
            ][..],
            WmCommand::NextWallpaper,
        ),
        (
            "Wallpaper: Random",
            "Hình nền: Ngẫu nhiên",
            "wallpaper-random · wallpaper random · hinh nen ngau nhien",
            &[
                "wallpaper-random",
                "wallpaper random",
                "random wallpaper",
                "hinh nen ngau nhien",
                "doi hinh nen ngau nhien",
            ][..],
            WmCommand::RandomWallpaper,
        ),
        (
            "Glass: Next variant",
            "Kính: Đổi kiểu kế",
            "glass-variant-next · glass next · doi kieu kinh",
            &["glass-variant-next", "glass next", "doi kieu kinh"][..],
            WmCommand::CycleGlassVariant,
        ),
        (
            "Glass: Next appearance",
            "Kính: Đổi tông sáng/tối",
            "glass-appearance-next · appearance next · doi tong kinh",
            &["glass-appearance-next", "appearance next", "doi tong kinh"][..],
            WmCommand::CycleGlassAppearance,
        ),
        (
            "Theme: Next preset",
            "Giao diện: Đổi preset kế",
            "theme-next · theme next · cycle theme · doi preset · doi theme",
            &[
                "theme-next",
                "theme next",
                "cycle theme",
                "doi preset",
                "doi theme",
            ][..],
            WmCommand::CycleTheme,
        ),
        (
            "Language: Toggle EN/VI",
            "Ngôn ngữ: Đổi EN/VI",
            "lang-toggle · toggle lang · switch language · doi ngon ngu · ngon ngu",
            &[
                "lang-toggle",
                "toggle lang",
                "switch language",
                "doi ngon ngu",
                "ngon ngu",
            ][..],
            WmCommand::ToggleLanguage,
        ),
        (
            "System: Refresh state",
            "Hệ thống: Làm mới trạng thái",
            "refresh-state · refresh state · lam moi trang thai · cap nhat trang thai",
            &[
                "refresh-state",
                "refresh state",
                "lam moi trang thai",
                "cap nhat trang thai",
            ][..],
            WmCommand::RefreshState,
        ),
        (
            "System: Switch to Windows mode",
            "Hệ thống: Chuyển sang chế độ Windows",
            "switch-windows · windows mode · che do windows · taskbar",
            &[
                "switch-windows",
                "windows mode",
                "che do windows",
                "thoat frostbar",
            ][..],
            WmCommand::SwitchWindows,
        ),
    ] {
        let before = out.len();
        push_command(
            out,
            term,
            lang,
            title_en,
            title_vi,
            subtitle,
            PaletteAction::WmCmd(cmd.clone()),
        );
        if out.len() == before {
            if let Some((score, _)) = aliases.iter().find_map(|a| fuzzy_score(term, a)) {
                let title = if lang == Lang::Vi { title_vi } else { title_en };
                out.push(PaletteEntry {
                    mode: PaletteMode::Commands,
                    title: title.to_string(),
                    subtitle: subtitle.to_string(),
                    badge: "CMD".into(),
                    action: PaletteAction::WmCmd(cmd),
                    score,
                    match_indices: Vec::new(),
                });
            }
        }
    }
    let audio_filter = lower_term
        .strip_prefix("audio")
        .map(|r| r.trim())
        .filter(|_| lower_term == "audio" || lower_term.starts_with("audio "));
    for dev in ctx.audio_outputs {
        let star = if dev.is_default { "★ " } else { "" };
        let title = format!("Audio: {star}{}", dev.name);
        let matched = if let Some(sub) = audio_filter {
            fuzzy_score(sub, &dev.name).map(|(sc, _)| (sc + 50, Vec::new()))
        } else {
            fuzzy_score(term, &title)
        };
        if let Some((score, match_indices)) = matched {
            let mute_str = if dev.is_muted { " · Muted" } else { "" };
            out.push(PaletteEntry {
                mode: PaletteMode::Commands,
                title,
                subtitle: format!("{}%{}", dev.volume, mute_str),
                badge: "OUT".into(),
                action: PaletteAction::SetAudioOutput(dev.id.clone()),
                score,
                match_indices,
            });
        }
    }
    // Quick Actions: Power plans + Lock / Sleep (`> power ...`)
    let power_filter = lower_term
        .strip_prefix("power")
        .map(|r| r.trim())
        .filter(|_| lower_term == "power" || lower_term.starts_with("power "));
    for plan in ctx.power_plans {
        let star = if plan.active { "★ " } else { "" };
        let title = format!("Power: {star}{}", plan.name);
        let matched = if let Some(sub) = power_filter {
            fuzzy_score(sub, &plan.name).map(|(sc, _)| (sc + 50, Vec::new()))
        } else {
            fuzzy_score(term, &title)
        };
        if let Some((score, match_indices)) = matched {
            out.push(PaletteEntry {
                mode: PaletteMode::Commands,
                title,
                subtitle: if plan.active { "Active" } else { "power plan" }.into(),
                badge: "PWR".into(),
                action: PaletteAction::SetPowerPlan(plan.guid.clone()),
                score,
                match_indices,
            });
        }
    }
    let lock_before = out.len();
    push_command(
        out,
        term,
        lang,
        "Power: Lock",
        "Nguồn: Khóa máy",
        "power lock · lock-workstation · khoa may",
        PaletteAction::SysPower(PowerOp::Lock),
    );
    if out.len() == lock_before {
        if let Some((score, _)) = ["lock-workstation", "khoa may"]
            .iter()
            .find_map(|a| fuzzy_score(term, a))
        {
            out.push(PaletteEntry {
                mode: PaletteMode::Commands,
                title: if lang == Lang::Vi {
                    "Nguồn: Khóa máy"
                } else {
                    "Power: Lock"
                }
                .into(),
                subtitle: "power lock · lock-workstation · khoa may".into(),
                badge: "CMD".into(),
                action: PaletteAction::SysPower(PowerOp::Lock),
                score,
                match_indices: Vec::new(),
            });
        }
    }
    push_command(
        out,
        term,
        lang,
        "Power: Sleep",
        "Nguồn: Ngủ",
        "power sleep",
        PaletteAction::SysPower(PowerOp::Sleep),
    );
    push_command(
        out,
        term,
        lang,
        "Power: Restart",
        "Nguồn: Khởi động lại",
        "power restart · reboot",
        PaletteAction::SysPower(PowerOp::Restart),
    );
    push_command(
        out,
        term,
        lang,
        "Power: Shutdown",
        "Nguồn: Tắt máy",
        "power shutdown · tat may",
        PaletteAction::SysPower(PowerOp::Shutdown),
    );
    let recycle_before = out.len();
    push_command(
        out,
        term,
        lang,
        "System: Empty Recycle Bin",
        "Hệ thống: Dọn thùng rác",
        "empty recycle bin · trash · don thung rac",
        PaletteAction::EmptyRecycleBin,
    );
    if out.len() == recycle_before {
        if let Some((score, _)) = [
            "empty recycle bin",
            "recycle bin",
            "trash",
            "don thung rac",
            "thung rac",
        ]
        .into_iter()
        .find_map(|a| fuzzy_score(term, a))
        {
            out.push(PaletteEntry {
                mode: PaletteMode::Commands,
                title: if lang == Lang::Vi {
                    "Hệ thống: Dọn thùng rác"
                } else {
                    "System: Empty Recycle Bin"
                }
                .into(),
                subtitle: "empty recycle bin · trash · don thung rac".into(),
                badge: "CMD".into(),
                action: PaletteAction::EmptyRecycleBin,
                score,
                match_indices: Vec::new(),
            });
        }
    }
    push_command(
        out,
        term,
        lang,
        s.palette_clear_workspace_name,
        s.palette_clear_workspace_name,
        "rename-workspace --clear",
        PaletteAction::RenameWorkspace(None),
    );
    let autohide_before = out.len();
    push_command(
        out,
        term,
        lang,
        "Bar: Toggle auto-hide",
        "Thanh bar: Bật/tắt tự ẩn",
        "toggle-bar-autohide · tu an thanh bar",
        PaletteAction::WmCmd(WmCommand::ToggleBarAutohide),
    );
    if out.len() == autohide_before {
        if let Some((score, _)) = [
            "toggle-bar-autohide",
            "auto-hide",
            "autohide",
            "tu an thanh bar",
            "an thanh bar",
        ]
        .into_iter()
        .find_map(|a| fuzzy_score(term, a))
        {
            out.push(PaletteEntry {
                mode: PaletteMode::Commands,
                title: if lang == Lang::Vi {
                    "Thanh bar: Bật/tắt tự ẩn"
                } else {
                    "Bar: Toggle auto-hide"
                }
                .into(),
                subtitle: "toggle-bar-autohide · tu an thanh bar".into(),
                badge: "CMD".into(),
                action: PaletteAction::WmCmd(WmCommand::ToggleBarAutohide),
                score,
                match_indices: Vec::new(),
            });
        }
    }
    let startup_before = out.len();
    push_command(
        out,
        term,
        lang,
        "WM: Launch startup apps",
        "WM: Mở ứng dụng khởi động",
        "launch-startup · startup apps · mo ung dung khoi dong",
        PaletteAction::WmCmd(WmCommand::LaunchStartupApps),
    );
    if out.len() == startup_before {
        if let Some((score, _)) = [
            "launch-startup",
            "startup apps",
            "mo ung dung khoi dong",
            "khoi dong",
        ]
        .into_iter()
        .find_map(|a| fuzzy_score(term, a))
        {
            out.push(PaletteEntry {
                mode: PaletteMode::Commands,
                title: if lang == Lang::Vi {
                    "WM: Mở ứng dụng khởi động"
                } else {
                    "WM: Launch startup apps"
                }
                .into(),
                subtitle: "launch-startup · startup apps · mo ung dung khoi dong".into(),
                badge: "CMD".into(),
                action: PaletteAction::WmCmd(WmCommand::LaunchStartupApps),
                score,
                match_indices: Vec::new(),
            });
        }
    }
    if mode == PaletteMode::Commands
        || lower_term.starts_with("snap")
        || lower_term == "pip"
        || lower_term.starts_with("can cua")
        || lower_term.starts_with("goc")
    {
        let mut snap_chars = term.chars();
        let snap_prefix: String = snap_chars.by_ref().take(5).collect();
        let exact_snap = if snap_prefix.eq_ignore_ascii_case("snap ") {
            crate::wm::tree::SnapPreset::parse(snap_chars.as_str().trim())
        } else {
            None
        };
        for (preset, en, vi, sub, aliases) in [
            (
                crate::wm::tree::SnapPreset::Left,
                "Snap: Left",
                "Căn cửa sổ: Nửa trái",
                "snap left · can cua so",
                ["snap left", "can cua so", "nua trai"],
            ),
            (
                crate::wm::tree::SnapPreset::Right,
                "Snap: Right",
                "Căn cửa sổ: Nửa phải",
                "snap right · can cua so",
                ["snap right", "can cua so", "nua phai"],
            ),
            (
                crate::wm::tree::SnapPreset::TopLeft,
                "Snap: Top-Left",
                "Căn cửa sổ: Góc trên-trái",
                "snap top-left · can cua so · goc",
                ["snap top-left", "can cua so", "goc tren trai"],
            ),
            (
                crate::wm::tree::SnapPreset::TopRight,
                "Snap: Top-Right",
                "Căn cửa sổ: Góc trên-phải",
                "snap top-right · can cua so · goc",
                ["snap top-right", "can cua so", "goc tren phai"],
            ),
            (
                crate::wm::tree::SnapPreset::BottomLeft,
                "Snap: Bottom-Left",
                "Căn cửa sổ: Góc dưới-trái",
                "snap bottom-left · can cua so · goc",
                ["snap bottom-left", "can cua so", "goc duoi trai"],
            ),
            (
                crate::wm::tree::SnapPreset::BottomRight,
                "Snap: Bottom-Right",
                "Căn cửa sổ: Góc dưới-phải",
                "snap bottom-right · can cua so · goc",
                ["snap bottom-right", "can cua so", "goc duoi phai"],
            ),
            (
                crate::wm::tree::SnapPreset::Center,
                "Snap: Center",
                "Căn cửa sổ: Chính giữa",
                "snap center · can cua so",
                ["snap center", "can cua so", "chinh giua"],
            ),
            (
                crate::wm::tree::SnapPreset::Pip,
                "Snap: PiP",
                "Căn cửa sổ: PiP (góc dưới-phải)",
                "snap pip · can cua so · goc",
                ["snap pip", "can cua so", "goc pip"],
            ),
        ] {
            let action = PaletteAction::WmCmd(WmCommand::SnapFloating(preset));
            let title = if lang == Lang::Vi { vi } else { en };
            if exact_snap == Some(preset) {
                out.push(PaletteEntry {
                    mode: PaletteMode::Commands,
                    title: title.to_string(),
                    subtitle: sub.to_string(),
                    badge: "CMD".into(),
                    action,
                    score: i32::MAX,
                    match_indices: Vec::new(),
                });
                continue;
            }
            let before = out.len();
            push_command(out, term, lang, en, vi, sub, action.clone());
            if out.len() == before {
                if let Some((score, _)) = aliases.into_iter().find_map(|a| fuzzy_score(term, a)) {
                    out.push(PaletteEntry {
                        mode: PaletteMode::Commands,
                        title: title.to_string(),
                        subtitle: sub.to_string(),
                        badge: "CMD".into(),
                        action,
                        score,
                        match_indices: Vec::new(),
                    });
                }
            }
        }
    }
    false
}
