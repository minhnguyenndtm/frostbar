// Layout state publication and window placement for the built-in window manager.
use super::*;

impl super::WmRuntime {
    pub(super) fn arm_empty_ws_guard_if_needed(&mut self) {
        if self.tree.focused_hwnd.is_none() {
            self.empty_ws_guard_until = Some(Instant::now() + Duration::from_millis(500));
            let fg = unsafe { GetForegroundWindow().0 as isize };
            if self.tree.windows.contains_key(&fg) {
                let shell = unsafe { GetShellWindow() };
                if !shell.0.is_null() {
                    self.suppress_events = true;
                    focus_window_reliable(shell);
                    self.suppress_events = false;
                }
            }
        }
    }

    pub(super) fn sync_flags(&self) {
        self.resize_mode.store(
            self.tree.binding_mode.as_deref() == Some("resize"),
            Ordering::Release,
        );
        self.hk_handle
            .set_merge_mode(self.tree.binding_mode.as_deref() == Some("merge"));
        let mark_mode = match self.tree.binding_mode.as_deref() {
            Some("mark-set") => 1,
            Some("mark-jump") => 2,
            _ => 0,
        };
        self.hk_handle.set_mark_mode(mark_mode);
        self.hk_handle.set_resize_step(self.cfg.resize_step);
        self.paused.store(self.tree.paused, Ordering::Release);
        self.hk_handle
            .set_on_desk(self.tree.is_focused_monitor_on_desk());
        self.hk_handle
            .set_workspace_alt_tab(self.cfg.workspace_alt_tab);
        let cfg = self.state.config_snapshot();
        self.hk_handle
            .set_clipboard_win_v(cfg.clipboard_history && cfg.clipboard_win_v);
        let ipc = self.state.ipc_hwnd.load(Ordering::Acquire) as isize;
        self.hk_handle.set_ipc_hwnd(ipc);
    }

    pub(super) fn publish_state(&self) {
        let gs = self.tree.to_wm_state();
        if let Ok(mut guard) = self.state.wm.write() {
            *guard = gs;
        }
        self.state.notify(DIRTY_WM);
        self.sync_flags();
    }

    pub(super) fn publish_borders(&mut self, force_zorder: bool) {
        let enabled = self
            .state
            .live_borders_cfg
            .read()
            .ok()
            .and_then(|c| c.enabled)
            .unwrap_or(true);
        let smart_borders = self.cfg.smart_borders;
        let targets = if !enabled || self.tree.paused {
            Vec::new()
        } else {
            let mut list = Vec::new();
            for mon in &self.tree.monitors {
                let Some(ws_name) = self.tree.displayed_ws.get(&mon.id) else {
                    continue;
                };
                let Some(ws) = self.tree.workspaces.get(ws_name) else {
                    continue;
                };
                let solo = smart_borders && self.tree.is_solo_workspace(ws);
                let mut candidates: Vec<isize> = Vec::new();
                for hwnd_raw in ws.all_hwnds() {
                    let force_border = self
                        .tree
                        .windows
                        .get(&hwnd_raw)
                        .and_then(|w| w.border_override)
                        == Some(true);
                    if solo && !force_border && !ws.floating_order.contains(&hwnd_raw) {
                        continue;
                    }
                    candidates.push(hwnd_raw);
                }
                if !crate::wm::tree::is_desk_name(ws_name) {
                    for other in self.tree.workspaces.values() {
                        if other.monitor_id != mon.id || other.name == *ws_name {
                            continue;
                        }
                        for &hwnd_raw in &other.floating_order {
                            let sticky = self.tree.windows.get(&hwnd_raw).is_some_and(|w| w.sticky);
                            if sticky && !candidates.contains(&hwnd_raw) {
                                candidates.push(hwnd_raw);
                            }
                        }
                    }
                }
                for hwnd_raw in candidates {
                    let Some(w) = self.tree.windows.get(&hwnd_raw) else {
                        continue;
                    };
                    if w.border_override == Some(false) {
                        continue;
                    }
                    if matches!(w.mode, WindowMode::Fullscreen | WindowMode::Minimized) {
                        continue;
                    }
                    let hwnd = HWND(hwnd_raw as _);
                    unsafe {
                        if !IsWindow(hwnd).as_bool()
                            || !IsWindowVisible(hwnd).as_bool()
                            || IsIconic(hwnd).as_bool()
                        {
                            continue;
                        }
                        let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
                        if (ex & WS_EX_TOPMOST.0) != 0 {
                            continue;
                        }
                    }
                    let Some(frame) = extended_frame_rect(hwnd) else {
                        continue;
                    };
                    if frame.right - frame.left < 40 || frame.bottom - frame.top < 40 {
                        continue;
                    }
                    let cx = (frame.left + frame.right) / 2;
                    let cy = (frame.top + frame.bottom) / 2;
                    let target_dpi = self
                        .tree
                        .monitors
                        .iter()
                        .find(|m| {
                            cx >= m.rect.left
                                && cx < m.rect.right
                                && cy >= m.rect.top
                                && cy < m.rect.bottom
                        })
                        .map_or(mon.dpi, |m| m.dpi);
                    list.push(BorderTarget {
                        hwnd: hwnd_raw,
                        rect: [frame.left, frame.top, frame.right, frame.bottom],
                        dpi: target_dpi,
                        is_focused: self.tree.focused_hwnd == Some(hwnd_raw),
                        corner_radius: query_corner_radius(hwnd),
                    });
                }
            }
            // Keep focused border first, cap overlay count for low RAM.
            list.sort_by_key(|b| if b.is_focused { 0u8 } else { 1u8 });
            list.truncate(12);
            list
        };

        if force_zorder || targets != self.last_borders {
            self.last_borders = targets.clone();
            if let Ok(mut guard) = self.state.borders.write() {
                *guard = targets;
            }
            self.state.notify(DIRTY_BORDERS);
        }
    }

    pub(super) fn refresh_displayed_min_sizes(&mut self) {
        let mut to_query = Vec::new();
        for mon in &self.tree.monitors {
            let Some(ws_name) = self.tree.displayed_ws.get(&mon.id) else {
                continue;
            };
            let Some(ws) = self.tree.workspaces.get(ws_name) else {
                continue;
            };
            if let Some(root) = &ws.root {
                let mut leaves = Vec::new();
                root.collect_leaves(&mut leaves);
                for raw in leaves {
                    if self.ignored_uipi.contains(&raw) {
                        continue;
                    }
                    if matches!(
                        self.tree.windows.get(&raw).map(|w| w.mode),
                        Some(WindowMode::Tiling)
                    ) {
                        to_query.push(raw);
                    }
                }
            }
        }
        for raw in to_query {
            let hwnd = HWND(raw as _);
            let can_query = unsafe {
                IsWindow(hwnd).as_bool()
                    && IsWindowVisible(hwnd).as_bool()
                    && !IsIconic(hwnd).as_bool()
            };
            if !can_query {
                continue;
            }
            if let Some((mw, mh)) = query_min_track_size(hwnd) {
                self.tree.set_min_size(raw, mw, mh);
            }
        }
    }

    pub(super) fn hide_owned_companions_for(&mut self, owner_hwnds: &[isize]) {
        if owner_hwnds.is_empty() {
            return;
        }
        let owners: HashSet<isize> = owner_hwnds.iter().copied().collect();
        let managed: HashSet<isize> = self.tree.windows.keys().copied().collect();
        let found = find_owned_companions(&owners, &managed);
        for (owner, comps) in found {
            for comp in comps {
                if self.ignored_uipi.contains(&comp) {
                    continue;
                }
                let hwnd = HWND(comp as _);
                if !unsafe { IsWindowVisible(hwnd).as_bool() } {
                    continue;
                }
                mark_hidden(comp);
                let res = unsafe {
                    SetWindowPos(
                        hwnd,
                        HWND::default(),
                        0,
                        0,
                        0,
                        0,
                        SWP_HIDEWINDOW | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER,
                    )
                };
                if res.is_err() {
                    unmark_hidden(comp);
                    let err = unsafe { GetLastError() };
                    if err == ERROR_ACCESS_DENIED {
                        self.ignored_uipi.insert(comp);
                    }
                } else {
                    let list = self.hidden_companions.entry(owner).or_default();
                    if !list.contains(&comp) {
                        list.push(comp);
                    }
                }
            }
        }
    }

    pub(super) fn restore_owned_companions_for(&mut self, owner_raw: isize) {
        if let Some(comps) = self.hidden_companions.remove(&owner_raw) {
            for comp in comps {
                unmark_hidden(comp);
                unhide_hwnd(comp);
            }
        }
    }

    pub(super) fn apply_layout(&mut self, do_focus: bool, allow_cursor_jump: bool) {
        if self.tree.paused {
            self.publish_state();
            self.publish_borders(true);
            return;
        }
        self.suppress_events = true;
        self.refresh_displayed_min_sizes();
        let mut last_plan = None;

        for attempt in 0..3 {
            let plan = self.tree.compute_layout(&self.cfg);
            let mut removed_uipi = false;
            let mut need_relayout = false;

            // Defense-in-depth: never leave a minimized window on the displayed workspace hidden by us.
            for p in &plan.placements {
                if p.is_minimized && !self.ignored_uipi.contains(&p.hwnd) && is_hidden_by_us(p.hwnd)
                {
                    unmark_hidden(p.hwnd);
                    unhide_hwnd(p.hwnd);
                }
            }

            // 1. Show & position visible windows of target workspaces first (prevents flicker).
            let to_place: Vec<_> = plan
                .placements
                .iter()
                .filter(|p| p.visible && !self.ignored_uipi.contains(&p.hwnd))
                .collect();

            for p in &to_place {
                let hwnd = HWND(p.hwnd as _);
                if !unsafe { IsWindow(hwnd).as_bool() } {
                    continue;
                }
                unmark_hidden(p.hwnd);
                if !p.is_floating && !p.is_fullscreen && unsafe { IsZoomed(hwnd).as_bool() } {
                    self.last_placed_rects.remove(&p.hwnd);
                    unsafe {
                        let _ = ShowWindow(hwnd, SW_RESTORE);
                    }
                }
            }

            // Compute outer rects accounting for Windows invisible frame insets.
            let mut outer_rects: Vec<(isize, i32, i32, i32, i32, bool, Rect)> =
                Vec::with_capacity(to_place.len());
            for p in &to_place {
                let hwnd = HWND(p.hwnd as _);
                if !unsafe { IsWindow(hwnd).as_bool() } {
                    continue;
                }
                let (li, ti, ri, bi) = invisible_frame_insets(hwnd);
                let x = p.rect.left - li;
                let y = p.rect.top - ti;
                let w = (p.rect.width() + li + ri).max(80);
                let h = (p.rect.height() + ti + bi).max(60);
                let need_show = !unsafe { IsWindowVisible(hwnd).as_bool() };
                let unchanged = !need_show
                    && self
                        .last_placed_rects
                        .get(&p.hwnd)
                        .is_some_and(|r| *r == p.rect);
                if !unchanged || need_show {
                    outer_rects.push((p.hwnd, x, y, w, h, need_show, p.rect));
                }
            }

            if !outer_rects.is_empty() {
                let mut batch_ok = false;
                unsafe {
                    if let Ok(mut hdwp) = BeginDeferWindowPos(outer_rects.len() as i32) {
                        let mut all_ok = true;
                        for &(raw, x, y, w, h, need_show, _) in &outer_rects {
                            let flags = SWP_NOACTIVATE
                                | SWP_NOZORDER
                                | SWP_FRAMECHANGED
                                | if need_show {
                                    SWP_SHOWWINDOW
                                } else {
                                    Default::default()
                                };
                            match DeferWindowPos(
                                hdwp,
                                HWND(raw as _),
                                HWND::default(),
                                x,
                                y,
                                w,
                                h,
                                flags,
                            ) {
                                Ok(next) => hdwp = next,
                                Err(_) => {
                                    all_ok = false;
                                    break;
                                }
                            }
                        }
                        if all_ok && EndDeferWindowPos(hdwp).is_ok() {
                            batch_ok = true;
                        }
                    }
                }
                if batch_ok {
                    for &(raw, _, _, _, _, _, rect) in &outer_rects {
                        self.last_placed_rects.insert(raw, rect);
                    }
                } else {
                    for &(raw, x, y, w, h, need_show, rect) in &outer_rects {
                        let flags = SWP_NOACTIVATE
                            | SWP_NOZORDER
                            | SWP_FRAMECHANGED
                            | if need_show {
                                SWP_SHOWWINDOW
                            } else {
                                Default::default()
                            };
                        let res = unsafe {
                            SetWindowPos(HWND(raw as _), HWND::default(), x, y, w, h, flags)
                        };
                        if res.is_err() {
                            self.last_placed_rects.remove(&raw);
                            let err = unsafe { GetLastError() };
                            if err == ERROR_ACCESS_DENIED {
                                self.ignored_uipi.insert(raw);
                                if self.tree.remove_window(raw) {
                                    removed_uipi = true;
                                }
                            }
                        } else {
                            self.last_placed_rects.insert(raw, rect);
                        }
                    }
                }
            }

            // Verify actual DWM frames after placement so late/timed-out WM_GETMINMAXINFO clamps re-tile immediately.
            if !outer_rects.is_empty() {
                for p in &to_place {
                    if p.is_floating || p.is_fullscreen || self.ignored_uipi.contains(&p.hwnd) {
                        continue;
                    }
                    let hwnd = HWND(p.hwnd as _);
                    let checkable = unsafe {
                        IsWindow(hwnd).as_bool()
                            && IsWindowVisible(hwnd).as_bool()
                            && !IsIconic(hwnd).as_bool()
                            && !IsZoomed(hwnd).as_bool()
                    };
                    if !checkable {
                        continue;
                    }
                    let Some(frame) = extended_frame_rect(hwnd) else {
                        continue;
                    };
                    let actual = rect_to_wm(frame);
                    if actual.width() > p.rect.width() + 2 || actual.height() > p.rect.height() + 2
                    {
                        self.last_placed_rects.remove(&p.hwnd);
                        let cur_min = self
                            .tree
                            .windows
                            .get(&p.hwnd)
                            .map(|w| w.min_size)
                            .unwrap_or((0, 0));
                        let queried = query_min_track_size(hwnd);
                        if let Some((mw, mh)) =
                            detect_clamped_min_size(p.rect, actual, cur_min, queried)
                        {
                            if self.tree.set_min_size(p.hwnd, mw, mh) && attempt < 2 {
                                need_relayout = true;
                            }
                        }
                    }
                }
            }

            // 2. Focus target window before hiding previous workspace windows.
            if do_focus && attempt == 0 {
                if let Some(fh) = plan.focus_hwnd {
                    self.empty_ws_guard_until = None;
                    self.overlay_over_empty_ws = false;
                    focus_window_reliable(HWND(fh as _));
                } else {
                    self.empty_ws_guard_until = Some(Instant::now() + Duration::from_millis(350));
                    self.overlay_over_empty_ws = false;
                    let fg = unsafe { GetForegroundWindow().0 as isize };
                    if self.tree.windows.contains_key(&fg) || plan.hide_hwnds.contains(&fg) {
                        let shell = unsafe { GetShellWindow() };
                        if !shell.0.is_null() {
                            focus_window_reliable(shell);
                        }
                    }
                }
            }

            for raw in &plan.show_hwnds {
                self.restore_owned_companions_for(*raw);
            }

            // 3. Hide windows on non-displayed workspaces.
            for raw in &plan.hide_hwnds {
                if self.ignored_uipi.contains(raw) {
                    continue;
                }
                let hwnd = HWND(*raw as _);
                if !unsafe { IsWindow(hwnd).as_bool() } {
                    continue;
                }
                if unsafe { IsWindowVisible(hwnd).as_bool() } {
                    mark_hidden(*raw);
                    self.last_placed_rects.remove(raw);
                    let res = unsafe {
                        SetWindowPos(
                            hwnd,
                            HWND::default(),
                            0,
                            0,
                            0,
                            0,
                            SWP_HIDEWINDOW
                                | SWP_NOACTIVATE
                                | SWP_NOMOVE
                                | SWP_NOSIZE
                                | SWP_NOZORDER,
                        )
                    };
                    if res.is_err() {
                        unmark_hidden(*raw);
                        let err = unsafe { GetLastError() };
                        if err == ERROR_ACCESS_DENIED {
                            self.ignored_uipi.insert(*raw);
                            if self.tree.remove_window(*raw) {
                                removed_uipi = true;
                            }
                        }
                    }
                }
            }

            self.hide_owned_companions_for(&plan.hide_hwnds);
            last_plan = Some(plan);
            if !removed_uipi && !need_relayout {
                break;
            }
        }

        persist_hidden_windows();

        // Optional cursor jump on explicit monitor switch.
        let cur_mon_id = self.tree.focused_monitor().map(|m| m.id.clone());
        if let Some(plan) = last_plan {
            if allow_cursor_jump
                && self.cfg.cursor_jump
                && cur_mon_id.is_some()
                && cur_mon_id != self.last_focus_mon_id
            {
                let target_pt = plan
                    .focus_hwnd
                    .and_then(|fh| plan.placements.iter().find(|p| p.hwnd == fh))
                    .map(|p| p.rect.center())
                    .or_else(|| {
                        self.tree
                            .focused_monitor()
                            .map(|m| self.tree.usable_area(m, &self.cfg).center())
                    });
                if let Some((cx, cy)) = target_pt {
                    unsafe {
                        let _ = SetCursorPos(cx, cy);
                    }
                }
            }
        }
        self.last_focus_mon_id = cur_mon_id;

        self.suppress_events = false;
        self.publish_state();
        self.publish_borders(true);
    }

    pub(super) fn scan_initial_windows(&mut self) {
        struct Ctx {
            hwnds: Vec<isize>,
        }
        unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
            let ctx = &mut *(lparam.0 as *mut Ctx);
            ctx.hwnds.push(hwnd.0 as isize);
            BOOL(1)
        }
        let mut ctx = Ctx { hwnds: Vec::new() };
        unsafe {
            let _ = EnumWindows(Some(cb), LPARAM(&mut ctx as *mut Ctx as isize));
        }

        let fg = unsafe { GetForegroundWindow().0 as isize };
        for raw in ctx.hwnds {
            let hwnd = HWND(raw as _);
            if let Some((rule, pid, title, proc_name, rect)) =
                evaluate_window_eligibility(hwnd, &self.cfg, &self.ignored_uipi)
            {
                let floating = rule.action == RuleAction::Floating;
                let ws_override = rule.workspace.clone().or_else(|| {
                    let midx = self.tree.monitor_idx_for_rect(rect);
                    let mid = self.tree.monitors.get(midx)?.id.as_str();
                    self.tree
                        .displayed_ws
                        .get(mid)
                        .filter(|n| !crate::wm::tree::is_desk_name(n))
                        .cloned()
                });
                if self.tree.add_window(
                    raw,
                    title,
                    proc_name,
                    rect,
                    floating,
                    ws_override.as_deref(),
                ) {
                    self.tree.set_window_pid(raw, pid);
                    self.apply_rule_match(raw, &rule);
                }
                if unsafe { IsIconic(hwnd).as_bool() } {
                    self.tree.set_minimized(raw, true);
                }
            }
        }
        if self.tree.windows.contains_key(&fg) {
            self.tree.set_focus(fg);
        }
        self.apply_layout(false, false);
    }
}
