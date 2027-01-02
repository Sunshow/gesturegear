use std::collections::HashMap;
#[cfg(target_os = "linux")]
use std::os::fd::BorrowedFd;
use std::ptr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use tiny_skia::Pixmap;
#[cfg(target_os = "linux")]
use wayland_client::protocol::{
    wl_buffer, wl_callback, wl_compositor, wl_output, wl_pointer, wl_region, wl_registry, wl_seat,
    wl_shm, wl_shm_pool, wl_surface, wl_touch,
};
#[cfg(target_os = "linux")]
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, WEnum};
#[cfg(target_os = "linux")]
use wayland_protocols::xdg::xdg_output::zv1::client::{
    zxdg_output_manager_v1::ZxdgOutputManagerV1,
    zxdg_output_v1::{self, ZxdgOutputV1},
};
#[cfg(target_os = "linux")]
use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::{
    zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1,
    zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1,
};
#[cfg(target_os = "linux")]
use wayland_protocols_wlr::layer_shell::v1::client::{
    zwlr_layer_shell_v1::{Layer, ZwlrLayerShellV1},
    zwlr_layer_surface_v1::{self, Anchor, KeyboardInteractivity, ZwlrLayerSurfaceV1},
};
#[cfg(target_os = "linux")]
use wayland_protocols_wlr::virtual_pointer::v1::client::{
    zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1,
    zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1,
};

#[cfg(target_os = "macos")]
type Connection = crate::macos::PlatformConn;
#[cfg(target_os = "macos")]
type QueueHandle<T> = crate::macos::PlatformQh<T>;
#[cfg(target_os = "linux")]
#[allow(dead_code)]
type RenderShm = wl_shm::WlShm;
#[cfg(target_os = "macos")]
#[allow(dead_code)]
type RenderShm = ();

use crate::action::{
    commit_t9_text_with_policy, evdev_to_voice_key_spec, execute_action_with_policy,
    format_voice_key_short, is_action_blocked_in_secure_input, press_voice_key, release_voice_key,
    tap_voice_key,
};
use crate::agent_pad::{AgentHit, AgentPadLayout, ScrollStripMode, AGENT_MIN_SCALE};
use crate::config::{
    AppConfig, ContextActionItemConfig, CustomAppSceneConfig, PanelPlacement, PersistentState,
    RadialItemConfig, RadialTextDirection, ResolvedPalette, SavedLayoutGeometry,
    TrackpadCursorLocatorMode,
};
use crate::config_ui::{
    apply_config_hit, ConfigHit, ConfigUiLayout, ConfigUiState, TextOp, ZoneSel, SAVED_FLASH,
    VOICE_KEY_PRESETS,
};
use crate::context::{
    is_builtin_scene_enabled, match_custom_app_scene, poll_platform_context,
    resolve_finder_target_dir, resolved_builtin_scene_items, set_builtin_scene_enabled,
    spawn_compress_paths_to_zip, spawn_terminal_at_dir, spawn_web_search_or_open, BallOrbVisual,
    ContextEngine, ContextRingModel, ContextSceneId, ContextSnapshot, ContextThemeTint,
    ALL_CONTEXT_SCENES,
};
use crate::input::{
    hypr_ensure_noanim_layer_rule, VirtualInputEngine, BTN_LEFT, BTN_RIGHT, KEY_BACKSPACE,
    KEY_DOWN, KEY_ENTER, KEY_LEFT, KEY_PAGEDOWN, KEY_PAGEUP, KEY_RIGHT, KEY_SPACE, KEY_TAB, KEY_UP,
    MOD_SUPER,
};
use crate::keyboard::{KeyKind, KeyboardHit, KeyboardLayout, ModifierBank, KB_MIN_SCALE, KEYS_87};
use crate::modes::{
    canonical_layout_key, canonical_panels, default_layout_presets, parse_layout_action,
    parse_panel_list_expr, LayoutAction, ModeCycle, ModeId,
};
use crate::nine_grid::{
    long_press_options_for, LongPressBubble, NineGridGestureState, NineGridHit, NineGridLayout,
    NineGridStroke, LONG_PRESS_POPUP_MS, T9_MIN_SCALE,
};
use crate::nine_grid_render::draw_nine_grid;
use crate::t9_engine::{
    T9Engine, T9Output, T9SubMode, EN_IDLE_LEFT_PUNCT, SYMBOL_CATEGORIES, ZH_IDLE_LEFT_PUNCT,
};
#[cfg(target_os = "linux")]
use crate::render::copy_pixmap_to_argb8888;
use crate::render::{
    cursor_beacon_window_placement, draw_agent_config, draw_agent_pad_ext, draw_ball,
    draw_context_pill_bar, draw_context_ring, draw_cursor_beacon, draw_home_bar,
    draw_home_bar_grab_pill, draw_keyboard, draw_radial_menu, draw_selection_teardrop,
    draw_settings, draw_trackpad, selection_handle_tip_from_window,
    selection_handle_window_origin, settings_active_items_for_view, settings_library_for_nav,
    ContextOverlayLayout, ContextPillBarLayout, ContextRingLayout, CursorBeaconVisual,
    FontRenderer, HomeBarVisualState, RadialHit, RadialLayout, SettingsCenterViewState,
    SettingsEditField, SettingsHit, SettingsNavTarget, SettingsRightTab, SettingsUiLayout,
    TrackpadHit, TrackpadShortcutFeedback, TrackpadZones, CURSOR_BEACON_WIN_SIZE,
    HOME_BAR_GRAB_H, HOME_BAR_GRAB_W, HOME_BAR_WIN_H, HOME_BAR_WIN_W, SEL_HANDLE_H, SEL_HANDLE_W,
    SETTINGS_ITEM_STYLES, THEME_PRESETS, TRACKPAD_MIN_SCALE,
};
use crate::updater::UpdaterHandle;

const PANEL_GAP: i32 = 12;
const DRAG_LOCK_IDLE_TIMEOUT: Duration = Duration::from_secs(6);
pub const CURSOR_BEACON_DURATION_MS: u64 = 240;
pub const CURSOR_BEACON_FRAME_MS: u64 = 16;
pub const CURSOR_BEACON_COOLDOWN_MS: u64 = 1500;
pub const CURSOR_HALO_DIM_AFTER_MS: u64 = 6000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceRole {
    Ball = 0,
    Radial = 1,
    Trackpad = 2,
    Keyboard = 3,
    Agent = 4,
    Settings = 5,
    ContextBar = 6,
    SelHandleStart = 8,
    SelHandleEnd = 9,
    HomeBar = 12,
    NineGrid = 14,
    HomeBarHud = 15,
    CursorBeacon = 16,
}

impl SurfaceRole {
    #[cfg(target_os = "macos")]
    pub fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::Ball),
            1 => Some(Self::Radial),
            2 => Some(Self::Trackpad),
            3 => Some(Self::Keyboard),
            4 => Some(Self::Agent),
            5 => Some(Self::Settings),
            6 => Some(Self::ContextBar),
            8 => Some(Self::SelHandleStart),
            9 => Some(Self::SelHandleEnd),
            12 => Some(Self::HomeBar),
            14 => Some(Self::NineGrid),
            15 => Some(Self::HomeBarHud),
            16 => Some(Self::CursorBeacon),
            _ => None,
        }
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy)]
pub enum CallbackData {
    PosSync {
        role: SurfaceRole,
        x: i32,
        y: i32,
    },
}

/// 保证 Layer-Shell set_margin 高刷拖动零抖动的位置同步器
#[allow(dead_code)]
pub struct SyncedPos {
    pub active_x: i32,
    pub active_y: i32,
    pub target_x: i32,
    pub target_y: i32,
    pub sync_inflight: bool,
}

impl SyncedPos {
    pub fn new(x: i32, y: i32) -> Self {
        Self {
            active_x: x,
            active_y: y,
            target_x: x,
            target_y: y,
            sync_inflight: false,
        }
    }
}

#[cfg(target_os = "linux")]
struct ShmSlot {
    fd: i32,
    ptr: *mut u8,
    size: usize,
    width: u32,
    height: u32,
    buffer: wl_buffer::WlBuffer,
    busy: bool,
}

#[cfg(target_os = "linux")]
impl ShmSlot {
    fn create(
        shm: &wl_shm::WlShm,
        qh: &QueueHandle<AppState>,
        slot_id: usize,
        role: SurfaceRole,
        width: u32,
        height: u32,
    ) -> Option<Self> {
        let stride = (width * 4) as usize;
        let size = stride * (height as usize);
        if size == 0 {
            return None;
        }
        unsafe {
            let name = b"gesturegear-shm\0";
            let fd = libc::memfd_create(name.as_ptr() as *const libc::c_char, libc::MFD_CLOEXEC);
            if fd < 0 {
                return None;
            }
            if libc::ftruncate(fd, size as libc::off_t) != 0 {
                libc::close(fd);
                return None;
            }
            let ptr = libc::mmap(
                ptr::null_mut(),
                size,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                fd,
                0,
            );
            if ptr == libc::MAP_FAILED {
                libc::close(fd);
                return None;
            }
            let borrowed = BorrowedFd::borrow_raw(fd);
            let pool = shm.create_pool(borrowed, size as i32, qh, ());
            let buffer = pool.create_buffer(
                0,
                width as i32,
                height as i32,
                (width * 4) as i32,
                wl_shm::Format::Argb8888,
                qh,
                (role, slot_id),
            );
            pool.destroy();
            Some(Self {
                fd,
                ptr: ptr as *mut u8,
                size,
                width,
                height,
                buffer,
                busy: false,
            })
        }
    }

    fn slice_mut(&mut self) -> &mut [u8] {
        unsafe { std::slice::from_raw_parts_mut(self.ptr, self.size) }
    }
}

#[cfg(target_os = "linux")]
impl Drop for ShmSlot {
    fn drop(&mut self) {
        self.buffer.destroy();
        unsafe {
            if !self.ptr.is_null() {
                libc::munmap(self.ptr as *mut libc::c_void, self.size);
            }
            if self.fd >= 0 {
                libc::close(self.fd);
            }
        }
    }
}

#[cfg(target_os = "linux")]
pub struct LayerWindow {
    pub role: SurfaceRole,
    pub wl_surface: wl_surface::WlSurface,
    pub layer_surface: ZwlrLayerSurfaceV1,
    pub logical_w: u32,
    pub logical_h: u32,
    pub pos: SyncedPos,
    pub configured: bool,
    pub configure_inflight: bool,
    pub pending_resize: Option<(u32, u32)>,
    pub needs_redraw: bool,
    transparency_percent: u8,
    slots: [Option<ShmSlot>; 2],
    pixmap: Option<Pixmap>,
}

#[cfg(target_os = "linux")]
impl LayerWindow {
    #[allow(clippy::too_many_arguments)]
    pub fn create(
        role: SurfaceRole,
        namespace: &str,
        compositor: &wl_compositor::WlCompositor,
        layer_shell: &ZwlrLayerShellV1,
        output: Option<&wl_output::WlOutput>,
        qh: &QueueHandle<AppState>,
        x: i32,
        y: i32,
        w: u32,
        h: u32,
    ) -> Self {
        let wl_surface = compositor.create_surface(qh, role);
        let layer_surface = layer_shell.get_layer_surface(
            &wl_surface,
            output,
            Layer::Overlay,
            namespace.to_string(),
            qh,
            role,
        );
        layer_surface.set_anchor(Anchor::Top | Anchor::Left);
        layer_surface.set_exclusive_zone(-1);
        layer_surface.set_keyboard_interactivity(KeyboardInteractivity::None);
        layer_surface.set_size(w, h);
        layer_surface.set_margin(y, 0, 0, x);
        // 首次 commit 不挂载 buffer，等待 compositor configure
        wl_surface.commit();

        Self {
            role,
            wl_surface,
            layer_surface,
            logical_w: w,
            logical_h: h,
            pos: SyncedPos::new(x, y),
            configured: false,
            configure_inflight: false,
            pending_resize: None,
            needs_redraw: true,
            transparency_percent: 0,
            slots: [None, None],
            pixmap: None,
        }
    }

    pub fn request_move(
        &mut self,
        new_x: i32,
        new_y: i32,
        _conn: &Connection,
        _qh: &QueueHandle<AppState>,
    ) {
        self.pos.target_x = new_x;
        self.pos.target_y = new_y;
    }

    /// 请求动态缩放与位移同步（严格串行等待合成器 Configure -> ack_configure 后再挂载新尺寸 Buffer）
    pub fn request_resize_and_move(&mut self, new_w: u32, new_h: u32, new_x: i32, new_y: i32) {
        self.pos.target_x = new_x;
        self.pos.target_y = new_y;

        if !self.configure_inflight && new_w == self.logical_w && new_h == self.logical_h {
            self.pending_resize = None;
            return;
        }

        self.pending_resize = Some((new_w, new_h));
        if !self.configure_inflight {
            self.configure_inflight = true;
            self.pos.active_x = self.pos.target_x;
            self.pos.active_y = self.pos.target_y;
            self.layer_surface.set_size(new_w, new_h);
            self.layer_surface
                .set_margin(self.pos.active_y, 0, 0, self.pos.active_x);
            self.wl_surface.commit();
        }
    }

    /// 在合成器返回 Configure 并完成新 Buffer 提交后，若手指在往返期间继续滑动产生了更新的目标尺寸，则链式发起下一帧缩放
    pub fn flush_chained_resize_after_configure(&mut self) {
        if self.configure_inflight {
            return;
        }
        if let Some((pw, ph)) = self.pending_resize {
            if pw == self.logical_w && ph == self.logical_h {
                self.pending_resize = None;
            } else {
                self.configure_inflight = true;
                self.pos.active_x = self.pos.target_x;
                self.pos.active_y = self.pos.target_y;
                self.layer_surface.set_size(pw, ph);
                self.layer_surface
                    .set_margin(self.pos.active_y, 0, 0, self.pos.active_x);
                self.wl_surface.commit();
            }
        }
    }

    /// 在每轮输入事件批次结束时一次性提交最新坐标，零往返阻塞、120Hz 紧贴手指
    pub fn commit_pending_move(&mut self) {
        if self.configure_inflight {
            return;
        }
        if self.pos.active_x == self.pos.target_x && self.pos.active_y == self.pos.target_y {
            return;
        }
        self.pos.active_x = self.pos.target_x;
        self.pos.active_y = self.pos.target_y;
        self.layer_surface
            .set_margin(self.pos.active_y, 0, 0, self.pos.active_x);
        if !self.needs_redraw || !self.configured {
            self.wl_surface.commit();
        }
    }

    pub fn mark_buffer_released(&mut self, slot_id: usize) {
        if slot_id < 2 {
            if let Some(slot) = &mut self.slots[slot_id] {
                slot.busy = false;
            }
        }
    }

    pub fn render_with<F>(
        &mut self,
        shm: &wl_shm::WlShm,
        qh: &QueueHandle<AppState>,
        scale: i32,
        draw_fn: F,
    ) where
        F: FnOnce(&mut Pixmap, f32),
    {
        if !self.configured || self.configure_inflight {
            self.needs_redraw = true;
            return;
        }
        let scale_u = scale.max(1) as u32;
        let phys_w = self.logical_w.max(1) * scale_u;
        let phys_h = self.logical_h.max(1) * scale_u;

        if self
            .pixmap
            .as_ref()
            .map(|p| p.width() != phys_w || p.height() != phys_h)
            .unwrap_or(true)
        {
            self.pixmap = Pixmap::new(phys_w, phys_h);
        }
        let Some(pixmap) = &mut self.pixmap else {
            return;
        };

        // 选择空闲槽位（若两槽均忙则复用槽 0 并在必要时重建）
        let slot_idx = if self.slots[0].as_ref().map(|s| !s.busy).unwrap_or(true) {
            0
        } else if self.slots[1].as_ref().map(|s| !s.busy).unwrap_or(true) {
            1
        } else {
            0
        };

        let recreate = self.slots[slot_idx]
            .as_ref()
            .map(|s| s.width != phys_w || s.height != phys_h || s.busy)
            .unwrap_or(true);
        if recreate {
            self.slots[slot_idx] =
                ShmSlot::create(shm, qh, slot_idx, self.role, phys_w, phys_h);
        }

        let Some(slot) = &mut self.slots[slot_idx] else {
            return;
        };

        draw_fn(pixmap, scale_u as f32);
        copy_pixmap_to_argb8888(pixmap, slot.slice_mut(), self.transparency_percent);

        slot.busy = true;
        self.wl_surface.set_buffer_scale(scale.max(1));
        self.wl_surface.attach(Some(&slot.buffer), 0, 0);
        self.wl_surface
            .damage_buffer(0, 0, phys_w as i32, phys_h as i32);
        self.wl_surface.commit();
        self.needs_redraw = false;
    }

    pub fn set_empty_input_region(&self, compositor: &wl_compositor::WlCompositor, qh: &QueueHandle<AppState>) {
        let region = compositor.create_region(qh, ());
        // 空 region 表示完全点击穿透
        self.wl_surface.set_input_region(Some(&region));
        region.destroy();
        self.wl_surface.commit();
    }

    pub fn set_full_input_region(&self) {
        // None 表示整个 surface 区域可接收输入
        self.wl_surface.set_input_region(None);
        self.wl_surface.commit();
    }
}

#[cfg(target_os = "linux")]
impl Drop for LayerWindow {
    fn drop(&mut self) {
        self.layer_surface.destroy();
        self.wl_surface.destroy();
    }
}

#[cfg(target_os = "macos")]
#[allow(dead_code)]
pub struct LayerWindow {
    pub role: SurfaceRole,
    pub win_id: u64,
    pub handle: *mut std::ffi::c_void,
    pub logical_w: u32,
    pub logical_h: u32,
    pub pos: SyncedPos,
    pub configured: bool,
    pub configure_inflight: bool,
    pub needs_redraw: bool,
    /// macOS keeps an NSPanel's Cocoa-space frame when the screen coordinate
    /// system changes (for example after rotating a display). Force the next
    /// commit to call setFrame even when the logical top-left is unchanged.
    pub force_position_sync: bool,
    transparency_percent: u8,
    pixmap: Option<Pixmap>,
}

#[cfg(target_os = "macos")]
impl LayerWindow {
    pub fn create_macos_with_input(
        role: SurfaceRole,
        _namespace: &str,
        x: i32,
        y: i32,
        w: u32,
        h: u32,
        ignores_mouse: bool,
    ) -> Self {
        let win_id = crate::macos::next_window_id();
        // Unit tests can exercise the real gesture state machine off the AppKit main thread.
        let handle = if cfg!(test) {
            ptr::null_mut()
        } else {
            unsafe {
                crate::macos::gg_macos_window_create_with_input(
                    role as u32,
                    win_id,
                    x,
                    y,
                    w.max(1),
                    h.max(1),
                    ignores_mouse,
                )
            }
        };
        Self {
            role,
            win_id,
            handle,
            logical_w: w.max(1),
            logical_h: h.max(1),
            pos: SyncedPos::new(x, y),
            configured: true,
            configure_inflight: false,
            needs_redraw: true,
            force_position_sync: false,
            transparency_percent: 0,
            pixmap: None,
        }
    }

    pub fn request_move(
        &mut self,
        new_x: i32,
        new_y: i32,
        _conn: &Connection,
        _qh: &QueueHandle<AppState>,
    ) {
        self.pos.target_x = new_x;
        self.pos.target_y = new_y;
    }

    pub fn request_resize_and_move(&mut self, new_w: u32, new_h: u32, new_x: i32, new_y: i32) {
        let nw = new_w.max(1);
        let nh = new_h.max(1);
        self.pos.target_x = new_x;
        self.pos.target_y = new_y;
        if nw == self.logical_w
            && nh == self.logical_h
            && new_x == self.pos.active_x
            && new_y == self.pos.active_y
        {
            return;
        }
        self.logical_w = nw;
        self.logical_h = nh;
        self.pos.active_x = new_x;
        self.pos.active_y = new_y;
        self.needs_redraw = true;
        if !self.handle.is_null() {
            unsafe {
                crate::macos::gg_macos_window_set_rect(
                    self.handle,
                    self.pos.active_x,
                    self.pos.active_y,
                    self.logical_w,
                    self.logical_h,
                );
            }
        }
    }

    pub fn commit_pending_move(&mut self) {
        self.commit_display_position(self.pos.target_x, self.pos.target_y);
    }

    // The requested position stays available for layout persistence and restoration.
    fn commit_display_position(&mut self, x: i32, y: i32) {
        if !self.force_position_sync && self.pos.active_x == x && self.pos.active_y == y {
            return;
        }
        self.pos.active_x = x;
        self.pos.active_y = y;
        self.force_position_sync = false;
        if !self.handle.is_null() {
            unsafe {
                crate::macos::gg_macos_window_set_rect(
                    self.handle,
                    self.pos.active_x,
                    self.pos.active_y,
                    self.logical_w,
                    self.logical_h,
                );
            }
        }
    }

    fn mark_position_sync_required(&mut self) {
        self.force_position_sync = true;
    }

    pub fn render_with<F>(
        &mut self,
        _shm: &RenderShm,
        _qh: &QueueHandle<AppState>,
        scale: i32,
        draw_fn: F,
    ) where
        F: FnOnce(&mut Pixmap, f32),
    {
        if self.handle.is_null() {
            return;
        }
        let scale_u = scale.max(1) as u32;
        let phys_w = self.logical_w.max(1) * scale_u;
        let phys_h = self.logical_h.max(1) * scale_u;

        if self
            .pixmap
            .as_ref()
            .map(|p| p.width() != phys_w || p.height() != phys_h)
            .unwrap_or(true)
        {
            self.pixmap = Pixmap::new(phys_w, phys_h);
        }
        let Some(pixmap) = &mut self.pixmap else {
            return;
        };

        draw_fn(pixmap, scale_u as f32);
        unsafe {
            crate::macos::gg_macos_window_present_rgba(
                self.handle,
                pixmap.data().as_ptr(),
                phys_w,
                phys_h,
                scale.max(1),
            );
        }
        self.needs_redraw = false;
    }

    #[allow(dead_code)]
    pub fn set_empty_input_region_macos(&self) {
        if !self.handle.is_null() {
            unsafe {
                crate::macos::gg_macos_window_set_ignores_mouse(self.handle, true);
            }
        }
    }

    pub fn clear_visual_contents_macos(&self) {
        if !self.handle.is_null() {
            unsafe {
                crate::macos::gg_macos_window_clear_contents(self.handle);
            }
        }
    }

    pub fn set_full_input_region(&self) {
        if !self.handle.is_null() {
            unsafe {
                crate::macos::gg_macos_window_set_ignores_mouse(self.handle, false);
            }
        }
    }
}

impl LayerWindow {
    fn set_transparency(&mut self, percent: u8) {
        if self.transparency_percent == percent {
            return;
        }
        self.transparency_percent = percent;
        // AppKit 合成整个窗口（含独立的触控指示层），无需重绘内容。
        #[cfg(target_os = "macos")]
        {
            if !self.handle.is_null() {
                let opacity = f64::from(100 - percent) / 100.0;
                unsafe { crate::macos::gg_macos_window_set_opacity(self.handle, opacity) };
            }
            if self.role == SurfaceRole::HomeBar {
                // 小白条的抓取热区需要抵消窗口透明度。
                self.needs_redraw = true;
            }
        }
        #[cfg(target_os = "linux")]
        {
            self.needs_redraw = true;
        }
    }
}

#[cfg(target_os = "macos")]
impl Drop for LayerWindow {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe {
                crate::macos::gg_macos_window_destroy(self.handle);
            }
            self.handle = ptr::null_mut();
        }
    }
}

#[cfg(target_os = "macos")]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct MacKeyboardBounds {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

#[cfg(target_os = "macos")]
impl MacKeyboardBounds {
    // Keep the panel on the larger free side of the keyboard. If there is
    // little room, prioritize access to the ball itself over the outer ring.
    fn avoid_y(self, rect: (i32, i32, i32, i32), extra: i32, screen_h: i32) -> i32 {
        let (x, y, w, h) = rect;
        if self.width <= 0
            || self.height <= 0
            || x + w + extra <= self.x
            || x - extra >= self.x + self.width
        {
            return y;
        }
        let bottom = self.y + self.height;
        let margin = extra + 6;
        if y + h + margin <= self.y || y - margin >= bottom {
            return y;
        }
        let lo = 6;
        let hi = (screen_h - h - 6).max(lo);
        if self.y >= screen_h - bottom {
            (self.y - h - margin).clamp(lo, hi)
        } else {
            (bottom + margin).clamp(lo, hi)
        }
    }
}

#[cfg(target_os = "macos")]
#[derive(Debug, Clone, Copy)]
enum MacPointerGrab {
    Standard {
        role: SurfaceRole,
        win_id: u64,
    },
    TrackpadMainPad {
        win_id: u64,
        virt_lx: f64,
        virt_ly: f64,
        last_abs_global: (f64, f64),
    },
    ScrollStrip {
        role: SurfaceRole,
        win_id: u64,
        virt_lx: f64,
        virt_ly: f64,
        last_abs_global: (f64, f64),
        return_cursor: (f64, f64),
        warped: bool,
    },
    SelectionHandle {
        is_start: bool,
        grab_offset_x: f64,
        grab_offset_y: f64,
    },
}

#[cfg(target_os = "macos")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MacDirectTouchKind {
    Standard { role: SurfaceRole, win_id: u64 },
    SelectionHandle { is_start: bool },
    Ignored,
}

#[cfg(target_os = "macos")]
#[derive(Debug, Clone, Copy)]
struct MacDirectTouchRoute {
    source_win_id: u64,
    kind: MacDirectTouchKind,
    grab_offset_x: f64,
    grab_offset_y: f64,
}

#[derive(Debug, Clone)]
enum BallGesture {
    Idle,
    Pressed {
        touch_id: Option<i32>, // None 表示物理鼠标左键操作
        down_at: Instant,
        origin_win_x: i32,
        origin_win_y: i32,
        start_global_x: f64,
        start_global_y: f64,
        grab_offset_x: f64,
        grab_offset_y: f64,
    },
    Dragging {
        touch_id: Option<i32>,
        origin_win_x: i32,
        origin_win_y: i32,
        grab_offset_x: f64,
        grab_offset_y: f64,
    },
    RadialHold {
        touch_id: Option<i32>,
        origin_win_x: i32,
        origin_win_y: i32,
    },
}

struct RadialMenuState {
    window: LayerWindow,
    layout: RadialLayout,
    items: Vec<RadialItemConfig>,
    active_sector: Option<usize>,
    checked_sector: Option<usize>,
    sticky: bool,
}

#[derive(Debug, Clone)]
struct TrackpadTouchPoint {
    zone: TrackpadHit,
    start_lx: f64,
    start_ly: f64,
    last_lx: f64,
    last_ly: f64,
    start_global_x: f64,
    start_global_y: f64,
    down_at: Instant,
    max_move: f64,
}

impl TrackpadTouchPoint {
    fn is_drag_contact(&self) -> bool {
        matches!(
            self.zone,
            TrackpadHit::MainPad | TrackpadHit::BtnDragLock | TrackpadHit::BtnLeft
        )
    }
}

#[cfg(target_os = "macos")]
mod screenshot;

struct TrackpadState {
    window: LayerWindow,
    zones: TrackpadZones,
    touches: HashMap<i32, TrackpadTouchPoint>,
    header_grab: Option<(i32, i32, f64, f64)>,
    resize_grab: Option<ResizeGrab>,
    two_finger_gesture: bool,
    two_finger_start: Option<Instant>,
    two_finger_last_center: Option<(f64, f64)>,
    two_finger_moved: f64,
    last_single_tap: Option<(Instant, f64, f64)>,
    last_drag_activity: Instant,
    double_tap_dragging: bool,
    btn_left_finger_held: bool,
    right_flash_until: Option<Instant>,
    #[cfg(target_os = "macos")]
    screenshot: Option<screenshot::Screenshot>,
    voice_touch_id: Option<i32>,
    voice_flash_until: Option<Instant>,
    touch_indicator: Option<(f32, f32)>,
    last_resize_tap_at: Option<Instant>,
}

impl TrackpadState {
    fn is_escape_shortcut(action: &str) -> bool {
        action
            .trim()
            .strip_prefix("key:")
            .and_then(crate::action::parse_key_chord)
            == Some((0, crate::input::KEY_ESC))
    }

    fn placement(&self) -> PanelPlacement {
        PanelPlacement {
            x: self.window.pos.target_x,
            y: self.window.pos.target_y,
            scale: self.zones.scale as f32,
        }
    }
}

#[derive(Debug, Clone)]
struct KeyboardTouchPoint {
    hit: KeyboardHit,
    /// 按下时已解析的输出键码。fn 或系统偏好在抬手前可能改变。
    output_key: Option<u32>,
    start_lx: f64,
    start_ly: f64,
    start_global_x: f64,
    start_global_y: f64,
    max_move: f64,
}

#[derive(Debug, Clone, Copy)]
struct KeyRepeatState {
    touch_id: i32,
    keycode: u32,
    next_fire_at: Instant,
}

#[derive(Debug, Clone, Copy)]
struct ResizeGrab {
    orig_win_x: i32,
    orig_win_y: i32,
    start_lx: f64,
    start_ly: f64,
    start_w: u32,
    start_h: u32,
}

struct KeyboardState {
    window: LayerWindow,
    layout: KeyboardLayout,
    modifiers: ModifierBank,
    touches: HashMap<i32, KeyboardTouchPoint>,
    header_grab: Option<(i32, i32, f64, f64)>,
    resize_grab: Option<ResizeGrab>,
    repeat_state: Option<KeyRepeatState>,
    shortcut_flash: Option<(usize, Instant)>,
    /// 是否为 Agent 配置界面唤起的临时文本输入键盘（按键只改写配置，不注入到外部焦点窗口）
    aux_config_input: bool,
    last_resize_tap_at: Option<Instant>,
}

impl KeyboardState {
    fn last_release(&self, point: &KeyboardTouchPoint) -> Option<(crate::input::VkModifiers, u32)> {
        let code = point.output_key?;
        if self.touches.values().any(|t| t.output_key == Some(code)) {
            return None;
        }
        Some((self.modifiers.held_modifiers(), code))
    }
}

#[derive(Debug, Clone)]
struct NineGridTouchPoint {
    hit: NineGridHit,
    stroke: NineGridStroke,
    start_global_x: f64,
    start_global_y: f64,
}

struct NineGridState {
    window: LayerWindow,
    layout: NineGridLayout,
    gesture: NineGridGestureState,
    touches: HashMap<i32, NineGridTouchPoint>,
    header_grab: Option<(i32, i32, f64, f64)>,
    resize_grab: Option<ResizeGrab>,
    scroll_acc: f64,
    /// 最近一次九宫格文字/候选/空格点击的时间戳（用于高速连打防误触数字上滑）
    last_typing_input_at: Option<Instant>,
    last_resize_tap_at: Option<Instant>,
}

#[derive(Debug, Clone)]
struct AgentTouchPoint {
    hit: AgentHit,
    start_lx: f64,
    start_ly: f64,
    last_ly: f64,
    start_global_x: f64,
    start_global_y: f64,
    max_move: f64,
}

#[derive(Debug, Clone)]
struct AgentRepeatState {
    touch_id: i32,
    action: String,
    next_fire_at: Instant,
}

struct AgentPadState {
    window: LayerWindow,
    layout: AgentPadLayout,
    profile_idx: usize,
    touches: HashMap<i32, AgentTouchPoint>,
    header_grab: Option<(i32, i32, f64, f64)>,
    resize_grab: Option<ResizeGrab>,
    repeat_state: Option<AgentRepeatState>,
    card_flash: Option<(usize, Instant)>,
    voice_flash: Option<Instant>,
    voice_touch_id: Option<i32>,
    scroll_indicator_y: Option<f32>,
    scroll_detent_acc: f64,
    config_ui: Option<ConfigUiState>,
    inline_edit_mode: bool,
    last_resize_tap_at: Option<Instant>,
}

#[derive(Debug, Clone)]
struct SettingsTouchPoint {
    hit: SettingsHit,
    start_lx: f64,
    start_ly: f64,
    max_move: f64,
}

struct SettingsState {
    window: LayerWindow,
    layout: SettingsUiLayout,
    view: SettingsCenterViewState,
    saved_flash_until: Option<Instant>,
    scroll_acc: f64,
    touches: HashMap<i32, SettingsTouchPoint>,
    header_grab: Option<(i32, i32, f64, f64)>,
}

impl SettingsState {
    fn transparency_preview(&self) -> Option<u8> {
        self.touches.values().find_map(|point| match point.hit {
            SettingsHit::TransparencySlider(percent) => Some(percent),
            _ => None,
        })
    }
}

#[derive(Debug, Clone)]
struct ContextBarTouchPoint {
    hit: RadialHit,
    start_lx: f64,
    start_ly: f64,
    max_move: f64,
}

struct ContextBarState {
    window: LayerWindow,
    layout: ContextOverlayLayout,
    model: ContextRingModel,
    touches: HashMap<i32, ContextBarTouchPoint>,
    hovered_idx: Option<usize>,
    pressed_idx: Option<usize>,
    flash: Option<(usize, Instant)>,
    voice_touch_id: Option<i32>,
}

struct SelectionHandlesState {
    start_win: LayerWindow,
    end_win: LayerWindow,
    bounds: crate::context::SelectionBounds,
    dragging_start: Option<bool>,
}

struct HomeBarGrabSlot {
    window: LayerWindow,
    screen_origin: (i32, i32),
    hidden_during_drag: bool,
}

struct HomeBarState {
    window: LayerWindow,
    visual: HomeBarVisualState,
    flash_until: Option<Instant>,
}

#[derive(Debug, Clone, Default)]
struct CursorShakeDetector {
    last_dir_x: i8,
    leg_dist_x: f64,
    reversal_times: [Option<Instant>; 3],
    reversal_count: usize,
    last_triggered_at: Option<Instant>,
}

impl CursorShakeDetector {
    fn reset(&mut self) {
        self.last_dir_x = 0;
        self.leg_dist_x = 0.0;
        self.reversal_times = [None; 3];
        self.reversal_count = 0;
    }

    /// 在触控板主区域快速左右往复摇晃手指时触发主动寻回（420ms 内完成 3 次 >=14px 折返，900ms 防抖）
    fn feed(&mut self, dx: f64, dy: f64, now: Instant) -> bool {
        if dx.abs() < 0.8 || dy.abs() > dx.abs() * 1.45 {
            return false;
        }
        let dir = if dx > 0.0 { 1 } else { -1 };
        if self.last_dir_x == 0 || dir == self.last_dir_x {
            self.last_dir_x = dir;
            self.leg_dist_x += dx.abs();
            return false;
        }
        let completed_leg = self.leg_dist_x;
        self.last_dir_x = dir;
        self.leg_dist_x = dx.abs();
        if completed_leg < 14.0 {
            return false;
        }
        let window = Duration::from_millis(420);
        let mut kept = [None; 3];
        let mut n = 0usize;
        for idx in 0..self.reversal_count.min(3) {
            if let Some(t) = self.reversal_times[idx] {
                if now.saturating_duration_since(t) <= window && n < 2 {
                    kept[n] = Some(t);
                    n += 1;
                }
            }
        }
        kept[n] = Some(now);
        n += 1;
        self.reversal_times = kept;
        self.reversal_count = n;
        if n >= 3 {
            if self
                .last_triggered_at
                .is_some_and(|t| now.saturating_duration_since(t) < Duration::from_millis(900))
            {
                return false;
            }
            self.last_triggered_at = Some(now);
            self.reset();
            return true;
        }
        false
    }
}

struct CursorBeaconState {
    window: LayerWindow,
    visual: CursorBeaconVisual,
    beacon_started_at: Option<Instant>,
    halo_idle_since: Option<Instant>,
    visual_cleared: bool,
}

pub struct AppState {
    pub running: bool,
    pub config: AppConfig,
    pub palette: ResolvedPalette,
    pub persist: PersistentState,
    pub modes: ModeCycle,
    /// 当前展开的布局记忆标识（如 "agent+keyboard"、"agent" 或自定义布局名；全部收起时为 None）
    pub active_layout_key: Option<String>,
    pub font: FontRenderer,
    pub input_engine: VirtualInputEngine,
    /// 当前实际加载的配置文件路径（配置界面修改后写回该文件）
    pub config_path: std::path::PathBuf,
    pub updater: UpdaterHandle,
    #[allow(dead_code)]
    last_tray_update_label: String,

    // Wayland 全局对象
    #[cfg(target_os = "linux")]
    pub compositor: Option<wl_compositor::WlCompositor>,
    #[cfg(target_os = "linux")]
    pub shm: Option<wl_shm::WlShm>,
    #[cfg(target_os = "linux")]
    pub seat: Option<wl_seat::WlSeat>,
    #[cfg(target_os = "linux")]
    pub output: Option<wl_output::WlOutput>,
    #[cfg(target_os = "linux")]
    pub xdg_output_mgr: Option<ZxdgOutputManagerV1>,
    #[cfg(target_os = "linux")]
    pub xdg_output: Option<ZxdgOutputV1>,
    #[cfg(target_os = "linux")]
    pub layer_shell: Option<ZwlrLayerShellV1>,
    #[cfg(target_os = "linux")]
    pub vpointer_mgr: Option<ZwlrVirtualPointerManagerV1>,
    #[cfg(target_os = "linux")]
    pub vkeyboard_mgr: Option<ZwpVirtualKeyboardManagerV1>,
    #[cfg(target_os = "linux")]
    pub wl_touch: Option<wl_touch::WlTouch>,
    #[cfg(target_os = "linux")]
    pub wl_pointer: Option<wl_pointer::WlPointer>,

    // 屏幕几何与缩放
    pub output_phys_w: u32,
    pub output_phys_h: u32,
    pub output_scale: i32,
    pub screen_w: u32,
    pub screen_h: u32,
    #[cfg(target_os = "linux")]
    pub output_x: i32,
    #[cfg(target_os = "linux")]
    pub output_y: i32,
    #[cfg(target_os = "linux")]
    linux_cursor_estimate: Option<(f64, f64)>,

    // 窗口与手势状态
    pub ball_win: Option<LayerWindow>,
    pub ball_hidden: bool,
    ball_gesture: BallGesture,
    radial_state: Option<RadialMenuState>,
    trackpad_state: Option<TrackpadState>,
    keyboard_state: Option<KeyboardState>,
    nine_grid_state: Option<NineGridState>,
    t9_engine: Option<T9Engine>,
    agent_state: Option<AgentPadState>,
    settings_state: Option<SettingsState>,
    last_settings_nav: SettingsNavTarget,
    last_input_deck_mode: ModeId,
    context_engine: ContextEngine,
    context_bar_state: Option<ContextBarState>,
    quick_ring_open: bool,
    quick_ring_anchor: Option<(f64, f64)>,
    last_ball_tap_at: Option<Instant>,
    selection_handles_state: Option<SelectionHandlesState>,
    home_bar_grabs: Vec<HomeBarGrabSlot>,
    home_bar_state: Option<HomeBarState>,
    cursor_beacon_state: Option<CursorBeaconState>,
    last_pad_touch_ended_at: Option<Instant>,
    cursor_locator_disrupted: bool,
    pad_cursor_sliding: bool,
    cursor_shake_detector: CursorShakeDetector,
    pub voice_tap_recording: bool,
    pub capturing_voice_key: bool,
    pub secure_input_active: bool,
    pub secure_auto_switched_from_nine_grid: bool,
    pending_context_refresh_at: Option<Instant>,
    ax_busy_consecutive_timeouts: u8,
    context_ui_dirty: bool,
    last_context_ball_visual: Option<(BallOrbVisual, bool)>,
    ball_press_from_ring_hub: bool,
    #[allow(dead_code)]
    last_ax_recheck: Instant,

    // 鼠标回退交互状态（便于同时支持触屏与鼠标测试）
    #[cfg(target_os = "linux")]
    pointer_surface: Option<SurfaceRole>,
    #[cfg(target_os = "linux")]
    pointer_lx: f64,
    #[cfg(target_os = "linux")]
    pointer_ly: f64,
    #[cfg(target_os = "linux")]
    pointer_left_down: bool,

    #[cfg(target_os = "macos")]
    mac_pointer_grab: Option<MacPointerGrab>,
    #[cfg(target_os = "macos")]
    mac_direct_touches: HashMap<i32, MacDirectTouchRoute>,
    #[cfg(target_os = "macos")]
    mac_keyboard: MacKeyboardBounds,
    #[cfg(target_os = "macos")]
    mac_pending_keyboard: MacKeyboardBounds,
    #[cfg(target_os = "macos")]
    mac_deferred_destroy_windows: Vec<LayerWindow>,

    // 闲置半透明控制
    pub last_activity: Instant,
    pub is_idle_dimmed: bool,
}

impl AppState {
    pub fn new(config: AppConfig, reset_pos: bool, config_path: std::path::PathBuf) -> Self {
        let palette = config.resolve_palette();
        let modes = ModeCycle::new(&config.modes);
        let persist = if reset_pos {
            let s = PersistentState::default();
            s.save();
            s
        } else {
            PersistentState::load()
        };
        let font = FontRenderer::load_system_cjk();
        let updater = UpdaterHandle::new(
            config.auto_check_updates,
            Arc::new(|| crate::wake_event_loop()),
            Arc::new(|| crate::request_stop()),
        );

        let init_deck_mode = match config.default_keyboard.trim().to_ascii_lowercase().as_str() {
            "keyboard" | "87" if modes.contains(ModeId::Keyboard) => ModeId::Keyboard,
            "nine_grid" | "t9" if modes.contains(ModeId::NineGrid) => ModeId::NineGrid,
            _ if modes.contains(ModeId::Agent) => ModeId::Agent,
            _ if modes.contains(ModeId::NineGrid) => ModeId::NineGrid,
            _ => ModeId::Keyboard,
        };

        Self {
            running: true,
            config,
            palette,
            persist,
            modes,
            active_layout_key: None,
            font,
            input_engine: VirtualInputEngine::new(),
            config_path,
            updater,
            last_tray_update_label: String::new(),
            #[cfg(target_os = "linux")]
            compositor: None,
            #[cfg(target_os = "linux")]
            shm: None,
            #[cfg(target_os = "linux")]
            seat: None,
            #[cfg(target_os = "linux")]
            output: None,
            #[cfg(target_os = "linux")]
            xdg_output_mgr: None,
            #[cfg(target_os = "linux")]
            xdg_output: None,
            #[cfg(target_os = "linux")]
            layer_shell: None,
            #[cfg(target_os = "linux")]
            vpointer_mgr: None,
            #[cfg(target_os = "linux")]
            vkeyboard_mgr: None,
            #[cfg(target_os = "linux")]
            wl_touch: None,
            #[cfg(target_os = "linux")]
            wl_pointer: None,
            output_phys_w: 3392,
            output_phys_h: 2400,
            output_scale: 2,
            screen_w: 1696,
            screen_h: 1200,
            #[cfg(target_os = "linux")]
            output_x: 0,
            #[cfg(target_os = "linux")]
            output_y: 0,
            #[cfg(target_os = "linux")]
            linux_cursor_estimate: None,
            ball_win: None,
            ball_hidden: false,
            ball_gesture: BallGesture::Idle,
            radial_state: None,
            trackpad_state: None,
            keyboard_state: None,
            nine_grid_state: None,
            t9_engine: None,
            agent_state: None,
            settings_state: None,
            last_settings_nav: SettingsNavTarget::General,
            last_input_deck_mode: init_deck_mode,
            context_engine: ContextEngine::new(),
            context_bar_state: None,
            quick_ring_open: false,
            quick_ring_anchor: None,
            last_ball_tap_at: None,
            selection_handles_state: None,
            home_bar_grabs: Vec::new(),
            home_bar_state: None,
            cursor_beacon_state: None,
            last_pad_touch_ended_at: None,
            cursor_locator_disrupted: false,
            pad_cursor_sliding: false,
            cursor_shake_detector: CursorShakeDetector::default(),
            voice_tap_recording: false,
            capturing_voice_key: false,
            secure_input_active: false,
            secure_auto_switched_from_nine_grid: false,
            pending_context_refresh_at: None,
            ax_busy_consecutive_timeouts: 0,
            context_ui_dirty: false,
            last_context_ball_visual: None,
            ball_press_from_ring_hub: false,
            last_ax_recheck: Instant::now(),
            #[cfg(target_os = "linux")]
            pointer_surface: None,
            #[cfg(target_os = "linux")]
            pointer_lx: 0.0,
            #[cfg(target_os = "linux")]
            pointer_ly: 0.0,
            #[cfg(target_os = "linux")]
            pointer_left_down: false,
            #[cfg(target_os = "macos")]
            mac_pointer_grab: None,
            #[cfg(target_os = "macos")]
            mac_direct_touches: HashMap::new(),
            #[cfg(target_os = "macos")]
            mac_keyboard: MacKeyboardBounds::default(),
            #[cfg(target_os = "macos")]
            mac_pending_keyboard: MacKeyboardBounds::default(),
            #[cfg(target_os = "macos")]
            mac_deferred_destroy_windows: Vec::new(),
            last_activity: Instant::now(),
            is_idle_dimmed: false,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn create_overlay_window(
        &self,
        role: SurfaceRole,
        namespace: &str,
        qh: &QueueHandle<Self>,
        x: i32,
        y: i32,
        w: u32,
        h: u32,
    ) -> Option<LayerWindow> {
        self.create_overlay_window_with_input(role, namespace, qh, x, y, w, h, false)
    }

    #[allow(clippy::too_many_arguments)]
    fn create_overlay_window_with_input(
        &self,
        role: SurfaceRole,
        namespace: &str,
        qh: &QueueHandle<Self>,
        x: i32,
        y: i32,
        w: u32,
        h: u32,
        empty_input: bool,
    ) -> Option<LayerWindow> {
        #[cfg(target_os = "linux")]
        {
            let (Some(compositor), Some(layer_shell)) = (&self.compositor, &self.layer_shell)
            else {
                return None;
            };
            let win = LayerWindow::create(
                role,
                namespace,
                compositor,
                layer_shell,
                self.output.as_ref(),
                qh,
                x,
                y,
                w,
                h,
            );
            if empty_input {
                self.set_window_empty_input(&win, qh);
            }
            Some(win)
        }
        #[cfg(target_os = "macos")]
        {
            let _ = qh;
            Some(LayerWindow::create_macos_with_input(
                role,
                namespace,
                x,
                y,
                w,
                h,
                empty_input,
            ))
        }
    }

    #[allow(dead_code)]
    fn set_window_empty_input(&self, win: &LayerWindow, qh: &QueueHandle<Self>) {
        #[cfg(target_os = "linux")]
        if let Some(compositor) = &self.compositor {
            win.set_empty_input_region(compositor, qh);
        }
        #[cfg(target_os = "macos")]
        {
            let _ = qh;
            win.set_empty_input_region_macos();
        }
    }

    #[inline]
    const fn touch_latches_surface_origin(is_touch_id: bool) -> bool {
        cfg!(target_os = "linux") && is_touch_id
    }

    fn note_keyboard_held_modifiers_used(&mut self) {
        if let Some(kb) = &mut self.keyboard_state {
            if !kb.aux_config_input {
                kb.modifiers.mark_held_used();
            }
        }
    }

    fn dismiss_context_bar(&mut self) {
        if let Some(mut cb) = self.context_bar_state.take() {
            if cb.voice_touch_id.take().is_some() {
                release_voice_key(&mut self.input_engine, None);
            }
            #[cfg(target_os = "macos")]
            if self.mac_pointer_grab.is_some() || !self.mac_direct_touches.is_empty() {
                // 若当前正处于按住拖拽手势（例如在感应环/快捷圆环中心长按呼出全局轮盘），
                // 绝不可在按住中途 close/orderOut 承载 mouseDown 的 GGPanel，否则 AppKit 会中断后续
                // mouseDragged / mouseUp 事件流导致长按后无法滑动选扇区；先清空像素隐身，待松手后再销毁。
                cb.window.clear_visual_contents_macos();
                self.mac_deferred_destroy_windows.push(cb.window);
            }
        }
    }

    pub fn ball_surface_size(&self) -> u32 {
        self.config.ball_diameter + 14
    }

    pub fn init_surfaces(&mut self, qh: &QueueHandle<Self>) {
        // 先注册 no_anim 图层规则，消除 Hyprland 默认 ~380ms 的 layers 缓动拖影
        hypr_ensure_noanim_layer_rule();

        #[cfg(target_os = "linux")]
        {
            if self.compositor.is_none() || self.layer_shell.is_none() {
                eprintln!("[gesturegear] 错误: 当前合成器不支持 zwlr_layer_shell_v1");
                self.running = false;
                return;
            }

            // 初始化虚拟指针与虚拟键盘
            if let Some(vp_mgr) = &self.vpointer_mgr {
                let vp = vp_mgr.create_virtual_pointer(self.seat.as_ref(), qh, ());
                self.input_engine.set_virtual_pointer(vp);
            } else {
                eprintln!(
                    "[gesturegear] 警告: 未检测到 zwlr_virtual_pointer_manager_v1，虚拟鼠标将不可用"
                );
            }

            if let (Some(vk_mgr), Some(seat)) = (&self.vkeyboard_mgr, &self.seat) {
                let vk = vk_mgr.create_virtual_keyboard(seat, qh, ());
                self.input_engine.set_virtual_keyboard(vk);
            } else {
                eprintln!(
                    "[gesturegear] 警告: 未检测到 zwp_virtual_keyboard_manager_v1，快捷键发送将不可用"
                );
            }
        }

        let bsize = self.ball_surface_size();
        // 默认位置在屏幕内侧留足半径余量，开箱长按即可完整展开 360° 环形轮盘
        let default_x = (self.screen_w as i32 - bsize as i32 - 200).max(8);
        let default_y = ((self.screen_h as i32) * 2 / 5)
            .clamp(40, (self.screen_h as i32 - bsize as i32 - 12).max(40));

        let (bx, by) = self.clamp_ball_pos(
            self.persist.ball_x.unwrap_or(default_x),
            self.persist.ball_y.unwrap_or(default_y),
        );

        self.ball_win = self.create_overlay_window(
            SurfaceRole::Ball,
            "gesturegear-ball",
            qh,
            bx,
            by,
            bsize,
            bsize,
        );

        // 仅当上次退出前确实有面板处于展开态（panels_open == Some(true)）时才在启动时自动恢复展开；
        // 若用户之前已点 × 或点悬浮球收起了键盘/面板，重启时保持清爽的纯悬浮球状态。
        if self.config.restore_last_mode && self.persist.panels_open.unwrap_or(false) {
            if let Some((key, panels)) = self.resolve_saved_last_layout() {
                self.apply_layout(&key, &panels, qh);
            }
        }

        #[cfg(target_os = "macos")]
        {
            self.sync_edge_gesture_runtime(qh);
            self.refresh_platform_context(qh);
        }
    }

    pub fn is_aux_keyboard(&self) -> bool {
        self.keyboard_state
            .as_ref()
            .map(|kb| kb.aux_config_input)
            .unwrap_or(false)
    }

    pub fn is_agent_config_editing(&self) -> bool {
        self.agent_state
            .as_ref()
            .and_then(|ag| ag.config_ui.as_ref())
            .and_then(|cu| cu.editing.as_ref())
            .is_some()
    }

    pub fn is_settings_editing(&self) -> bool {
        self.settings_state
            .as_ref()
            .and_then(|st| st.view.editing.as_ref())
            .is_some()
    }

    pub fn is_internal_text_editing(&self) -> bool {
        self.is_settings_editing() || self.is_agent_config_editing()
    }

    /// 当前是否处于外部应用的密码框 / SecureEventInput 安全输入态（排除 GestureGear 内部设置与 Agent 配置输入框编辑）
    pub fn is_external_secure_input(&self) -> bool {
        if self.is_internal_text_editing() {
            return false;
        }
        if self.context_engine.last_snapshot.is_secure_input {
            return true;
        }
        #[cfg(all(target_os = "macos", not(test)))]
        if unsafe { crate::macos::gg_macos_is_secure_event_input_enabled() } {
            return true;
        }
        false
    }

    fn run_external_action(&mut self, action_spec: &str, conn: &Connection) {
        let secure = self.is_external_secure_input();
        let voice_key = self.config.agent.voice_key.clone();
        execute_action_with_policy(
            action_spec,
            &mut self.input_engine,
            conn,
            &voice_key,
            secure,
        );
    }

    fn abort_active_voice_recording(&mut self, conn: Option<&Connection>) {
        if self.voice_tap_recording {
            #[cfg(target_os = "macos")]
            let mac_conn = crate::macos::PlatformConn;
            #[cfg(target_os = "macos")]
            let eff_conn = conn.or(Some(&mac_conn));
            #[cfg(not(target_os = "macos"))]
            let eff_conn = conn;
            self.cancel_voice_tap_recording_if_active(eff_conn);
        }
        self.release_trackpad_voice(conn);
        self.release_agent_voice(conn);
        if let Some(cb) = &mut self.context_bar_state {
            if cb.voice_touch_id.take().is_some() {
                cb.window.needs_redraw = true;
            }
        }
        release_voice_key(&mut self.input_engine, conn);
    }

    pub fn is_panel_open(&self, mode: ModeId) -> bool {
        match mode {
            ModeId::Mouse => self.trackpad_state.is_some(),
            ModeId::Keyboard => self
                .keyboard_state
                .as_ref()
                .map(|kb| !kb.aux_config_input)
                .unwrap_or(false),
            ModeId::NineGrid => self.nine_grid_state.is_some(),
            ModeId::Agent => self.agent_state.is_some(),
            ModeId::Ball => !self.has_any_open_panel(),
        }
    }

    pub fn open_panels(&self) -> Vec<ModeId> {
        let mut out = Vec::with_capacity(4);
        for m in [
            ModeId::Mouse,
            ModeId::Agent,
            ModeId::NineGrid,
            ModeId::Keyboard,
        ] {
            if self.is_panel_open(m) {
                out.push(m);
            }
        }
        out
    }

    pub fn has_any_open_panel(&self) -> bool {
        self.is_panel_open(ModeId::Mouse)
            || self.is_panel_open(ModeId::NineGrid)
            || self.is_panel_open(ModeId::Keyboard)
            || self.is_panel_open(ModeId::Agent)
    }

    fn mark_all_open_panels_dirty(&mut self) {
        let t9_open = self.nine_grid_state.is_some();
        if let Some(bw) = &mut self.ball_win {
            bw.needs_redraw = true;
        }
        if let Some(tp) = &mut self.trackpad_state {
            tp.zones.nine_grid_active = t9_open;
            tp.window.needs_redraw = true;
        }
        if let Some(kb) = &mut self.keyboard_state {
            kb.layout.nine_grid_active = t9_open;
            kb.window.needs_redraw = true;
        }
        if let Some(ng) = &mut self.nine_grid_state {
            ng.window.needs_redraw = true;
        }
        if let Some(ag) = &mut self.agent_state {
            ag.layout.nine_grid_active = t9_open;
            ag.window.needs_redraw = true;
        }
        if let Some(st) = &mut self.settings_state {
            st.view.nine_grid_open = t9_open;
            st.window.needs_redraw = true;
        }
        if let Some(cb) = &mut self.context_bar_state {
            cb.window.needs_redraw = true;
        }
        if let Some(sh) = &mut self.selection_handles_state {
            sh.start_win.needs_redraw = true;
            sh.end_win.needs_redraw = true;
        }
    }

    fn clamp_ball_pos(&self, x: i32, y: i32) -> (i32, i32) {
        let bsize = self.ball_surface_size() as i32;
        let max_x = (self.screen_w as i32 - bsize - 4).max(4);
        let max_y = (self.screen_h as i32 - bsize - 4).max(4);
        (x.clamp(4, max_x), y.clamp(4, max_y))
    }

    /// 仅当悬浮球被拖到靠近屏幕边缘 (<= snap_dist) 时自动贴边吸附；在屏幕中间区域完全自由停放
    pub fn snap_ball_pos(
        x: i32,
        y: i32,
        bsize: i32,
        screen_w: i32,
        screen_h: i32,
        snap_dist: i32,
    ) -> (i32, i32) {
        let min_x = 6;
        let max_x = (screen_w - bsize - 6).max(min_x);
        let min_y = 6;
        let max_y = (screen_h - bsize - 6).max(min_y);
        let mut sx = x.clamp(min_x, max_x);
        let mut sy = y.clamp(min_y, max_y);
        let d = snap_dist.max(0);

        if sx <= min_x + d {
            sx = min_x;
        } else if sx >= max_x - d {
            sx = max_x;
        }

        let top_bar_y = 34.min(max_y);
        if sy <= top_bar_y + d {
            sy = top_bar_y;
        } else if sy >= max_y - d {
            sy = max_y;
        }
        (sx, sy)
    }

    fn clamp_rect_pos(&self, x: i32, y: i32, w: i32, h: i32) -> (i32, i32) {
        let max_x = (self.screen_w as i32 - w - 6).max(6);
        let max_y = (self.screen_h as i32 - h - 6).max(6);
        (x.clamp(6, max_x), y.clamp(6, max_y))
    }

    fn clamp_keyboard_pos(&self, x: i32, y: i32, kw: u32, kh: u32) -> (i32, i32) {
        let max_x = (self.screen_w as i32 - kw as i32 - 6).max(6);
        let max_y = (self.screen_h as i32 - kh as i32 - 6).max(6);
        (x.clamp(6, max_x), y.clamp(6, max_y))
    }

    pub fn touch_activity(&mut self) {
        self.last_activity = Instant::now();
        if self.is_idle_dimmed {
            self.is_idle_dimmed = false;
            if let Some(bw) = &mut self.ball_win {
                bw.needs_redraw = true;
            }
            if let Some(hb) = &mut self.home_bar_state {
                hb.visual.dimmed = false;
                hb.window.needs_redraw = true;
            }
            for slot in &mut self.home_bar_grabs {
                slot.window.needs_redraw = true;
            }
        }
    }

    /// 计算事件循环下一次需要唤醒的超时毫秒数（空闲时返回 -1 完全零唤醒休眠）
    pub fn next_timeout_ms(&self) -> i32 {
        let now = Instant::now();
        let mut min_wait: Option<Duration> = None;

        // 1. 长按定时器
        if let Some((_, deadline)) = self.next_shortcut_hold() {
            min_wait = Some(deadline.saturating_duration_since(now));
        }
        if let Some(deadline) = self.drag_lock_deadline() {
            let rem = deadline.saturating_duration_since(now);
            min_wait = Some(min_wait.map_or(rem, |m| m.min(rem)));
        }
        if let BallGesture::Pressed { down_at, .. } = &self.ball_gesture {
            let target = *down_at + Duration::from_millis(self.config.long_press_ms);
            let rem = target.saturating_duration_since(now);
            min_wait = Some(min_wait.map_or(rem, |m| m.min(rem)));
        }

        // 2. 虚拟触控板截图提示、右键与语音高亮定时器
        if let Some(tp) = &self.trackpad_state {
            #[cfg(target_os = "macos")]
            if let Some(shot) = tp.screenshot {
                let rem = shot.next_check.saturating_duration_since(now);
                min_wait = Some(min_wait.map_or(rem, |m| m.min(rem)));
            }
            if let Some(until) = tp.right_flash_until {
                let rem = until.saturating_duration_since(now);
                min_wait = Some(min_wait.map_or(rem, |m| m.min(rem)));
            }
            if let Some(until) = tp.voice_flash_until {
                let rem = until.saturating_duration_since(now);
                min_wait = Some(min_wait.map_or(rem, |m| m.min(rem)));
            }
        }

        // 3. 虚拟键盘快捷键栏闪烁复位与长按连发定时器
        if let Some(kb) = &self.keyboard_state {
            if let Some((_, until)) = kb.shortcut_flash {
                let rem = until.saturating_duration_since(now);
                min_wait = Some(min_wait.map_or(rem, |m| m.min(rem)));
            }
            if let Some(rep) = &kb.repeat_state {
                let rem = rep.next_fire_at.saturating_duration_since(now);
                min_wait = Some(min_wait.map_or(rem, |m| m.min(rem)));
            }
        }

        // 4. Agent 键盘卡片闪烁、语音高亮、配置保存提示与导航连发定时器
        if let Some(ag) = &self.agent_state {
            if let Some((_, until)) = ag.card_flash {
                let rem = until.saturating_duration_since(now);
                min_wait = Some(min_wait.map_or(rem, |m| m.min(rem)));
            }
            if let Some(until) = ag.voice_flash {
                let rem = until.saturating_duration_since(now);
                min_wait = Some(min_wait.map_or(rem, |m| m.min(rem)));
            }
            if let Some(cu) = &ag.config_ui {
                if let Some(until) = cu.saved_flash_until {
                    let rem = until.saturating_duration_since(now);
                    min_wait = Some(min_wait.map_or(rem, |m| m.min(rem)));
                }
            }
            if let Some(rep) = &ag.repeat_state {
                let rem = rep.next_fire_at.saturating_duration_since(now);
                min_wait = Some(min_wait.map_or(rem, |m| m.min(rem)));
            }
        }

        // 4b. 九宫格长按滑选气泡、退格连发与英文 [拼字母] 超时定时器
        if let Some(ng) = &self.nine_grid_state {
            if let Some(rep_at) = ng.gesture.repeat_backspace_next {
                let rem = rep_at.saturating_duration_since(now);
                min_wait = Some(min_wait.map_or(rem, |m| m.min(rem)));
            }
            if ng.gesture.bubble.is_none() && ng.gesture.flick_preview.is_none() {
                if let (Some(NineGridHit::DigitKey(d)), Some(press_at)) =
                    (ng.gesture.pressed_hit, ng.gesture.press_at)
                {
                    let moved = ((ng.gesture.last_pos.0 - ng.gesture.press_origin.0).powi(2)
                        + (ng.gesture.last_pos.1 - ng.gesture.press_origin.1).powi(2))
                    .sqrt();
                    let max_moved = ng
                        .touches
                        .values()
                        .map(|t| t.stroke.max_move)
                        .fold(moved, f64::max);
                    if (1..=9).contains(&d) && max_moved < 13.0 * (ng.layout.scale as f64) {
                        let sub = self
                            .t9_engine
                            .as_ref()
                            .map(|e| e.sub_mode)
                            .unwrap_or(T9SubMode::ZhT9);
                        if matches!(sub, T9SubMode::ZhT9 | T9SubMode::EnT9) {
                            let target = press_at + Duration::from_millis(LONG_PRESS_POPUP_MS);
                            let rem = target.saturating_duration_since(now);
                            min_wait = Some(min_wait.map_or(rem, |m| m.min(rem)));
                        }
                    }
                }
            }
            if let Some(eng) = &self.t9_engine {
                if let Some(ms) = eng.next_timeout_ms(now) {
                    let rem = Duration::from_millis(ms.max(1) as u64);
                    min_wait = Some(min_wait.map_or(rem, |m| m.min(rem)));
                }
            }
        }

        // 5. 智能情境环状轮盘闪烁、4 秒防误删护盾到期、配置面板保存提示及权限恢复自检定时器
        if self.context_ui_dirty {
            min_wait = Some(Duration::ZERO);
        }
        if let Some(cb) = &self.context_bar_state {
            if let Some((_, until)) = cb.flash {
                let rem = until.saturating_duration_since(now);
                min_wait = Some(min_wait.map_or(rem, |m| m.min(rem)));
            }
        }
        if let Some(st) = &self.settings_state {
            if let Some(until) = st.saved_flash_until {
                let rem = until.saturating_duration_since(now);
                min_wait = Some(min_wait.map_or(rem, |m| m.min(rem)));
            }
        }
        if let Some(hb) = &self.home_bar_state {
            if let Some(until) = hb.flash_until {
                let rem = until.saturating_duration_since(now);
                min_wait = Some(min_wait.map_or(rem, |m| m.min(rem)));
            }
        }
        if let Some(cb) = &self.cursor_beacon_state {
            if let Some(started) = cb.beacon_started_at {
                let end_at = started + Duration::from_millis(CURSOR_BEACON_DURATION_MS);
                let frame_rem = Duration::from_millis(CURSOR_BEACON_FRAME_MS)
                    .min(end_at.saturating_duration_since(now));
                min_wait = Some(min_wait.map_or(frame_rem, |m| m.min(frame_rem)));
            } else if cb.visual.show_halo && !cb.visual.halo_dimmed {
                if let Some(since) = cb.halo_idle_since {
                    let target = since + Duration::from_millis(CURSOR_HALO_DIM_AFTER_MS);
                    let rem = target.saturating_duration_since(now);
                    min_wait = Some(min_wait.map_or(rem, |m| m.min(rem)));
                }
            }
        }
        if let Some(until) = self.context_engine.undo_delete_until {
            let rem = until.saturating_duration_since(now);
            min_wait = Some(min_wait.map_or(rem, |m| m.min(rem)));
        }
        if let Some(until) = self.pending_context_refresh_at {
            let rem = until.saturating_duration_since(now);
            min_wait = Some(min_wait.map_or(rem, |m| m.min(rem)));
        }
        #[cfg(target_os = "macos")]
        if self.config.smart_context.enabled && !self.context_engine.last_snapshot.ax_trusted {
            let target = self.last_ax_recheck + Duration::from_millis(1500);
            let rem = target.saturating_duration_since(now);
            min_wait = Some(min_wait.map_or(rem, |m| m.min(rem)));
        }

        // 6. 悬浮球闲置半透明定时器（仅在全部面板收起态且未打开轮盘/划词待命时变淡）
        if !self.is_idle_dimmed
            && !self.has_any_open_panel()
            && self.radial_state.is_none()
            && self.context_bar_state.is_none()
            && !self.context_engine.last_snapshot.touch_select_armed
            && matches!(self.ball_gesture, BallGesture::Idle)
        {
            let target = self.last_activity + Duration::from_millis(self.config.idle_timeout_ms);
            let rem = target.saturating_duration_since(now);
            min_wait = Some(min_wait.map_or(rem, |m| m.min(rem)));
        }

        match min_wait {
            Some(d) => (d.as_millis() as i32).max(1),
            None => -1,
        }
    }

    fn advance_ball_long_press(&mut self, now: Instant, qh: &QueueHandle<Self>) {
        let mut trigger_long_press: Option<(Option<i32>, i32, i32)> = None;
        if let BallGesture::Pressed {
            touch_id,
            down_at,
            origin_win_x,
            origin_win_y,
            ..
        } = &self.ball_gesture
        {
            if now.duration_since(*down_at) >= Duration::from_millis(self.config.long_press_ms) {
                trigger_long_press = Some((*touch_id, *origin_win_x, *origin_win_y));
            }
        }
        if let Some((tid, ox, oy)) = trigger_long_press {
            let was_from_ring_hub = std::mem::replace(&mut self.ball_press_from_ring_hub, false);
            self.ball_gesture = BallGesture::RadialHold {
                touch_id: tid,
                origin_win_x: ox,
                origin_win_y: oy,
            };
            // macOS 单击按当前情境展开，长按始终保留用户配置的全局轮盘。
            // Wayland 保留静默微标球长按滑选当前情境的行为。
            if cfg!(target_os = "linux")
                && !was_from_ring_hub
                && self.config.smart_context.enabled
                && self.config.smart_context.normalized_trigger_mode() == "calm"
                && self.context_bar_state.is_none()
            {
                if let Some(ring) = &self.context_engine.ring {
                    let ctx_items: Vec<RadialItemConfig> = ring
                        .items
                        .iter()
                        .map(|it| RadialItemConfig {
                            label: it.label.clone(),
                            action: it.action.clone(),
                        })
                        .collect();
                    if !ctx_items.is_empty() {
                        self.open_radial_menu_with_items(
                            qh,
                            false,
                            ctx_items,
                            None,
                            self.config.radial.outer_radius,
                        );
                    } else {
                        self.open_radial_menu(qh, false);
                    }
                } else {
                    self.open_radial_menu(qh, false);
                }
            } else {
                self.open_radial_menu(qh, false);
            }
        }
    }

    /// 处理定时器到期与按需重绘
    pub fn tick_timers_and_render(&mut self, conn: &Connection, qh: &QueueHandle<Self>) {
        let now = Instant::now();
        if self.drag_lock_deadline().is_some_and(|deadline| now >= deadline) {
            self.interrupt_drag_lock(qh);
        }
        self.advance_shortcut_hold(now, qh);
        self.advance_ball_long_press(now, qh);

        // 2. 检查虚拟触控板截图提示、右键与语音闪烁复位
        if let Some(tp) = &mut self.trackpad_state {
            #[cfg(target_os = "macos")]
            tp.tick_screenshot(now);
            if let Some(until) = tp.right_flash_until {
                if now >= until {
                    tp.right_flash_until = None;
                    tp.window.needs_redraw = true;
                }
            }
            if let Some(until) = tp.voice_flash_until {
                if now >= until {
                    tp.voice_flash_until = None;
                    tp.window.needs_redraw = true;
                }
            }
        }

        // 3. 检查虚拟键盘快捷键栏闪烁复位与长按连发
        let mut fire_repeat_key: Option<u32> = None;
        let rep_interval = Duration::from_millis(self.config.keyboard.repeat_interval_ms.max(20));
        if let Some(kb) = &mut self.keyboard_state {
            if let Some((_, until)) = kb.shortcut_flash {
                if now >= until {
                    kb.shortcut_flash = None;
                    kb.window.needs_redraw = true;
                }
            }
            if let Some(rep) = &mut kb.repeat_state {
                if now >= rep.next_fire_at {
                    fire_repeat_key = Some(rep.keycode);
                    rep.next_fire_at = now + rep_interval;
                }
            }
        }
        if let Some(keycode) = fire_repeat_key {
            self.input_engine.vk_key_repeat(keycode);
        }

        // 4. 检查 Agent 键盘闪烁复位与连发动作
        let mut fire_agent_action: Option<String> = None;
        let agent_rep_interval =
            Duration::from_millis(self.config.agent.repeat_interval_ms.max(25));
        if let Some(ag) = &mut self.agent_state {
            if let Some((_, until)) = ag.card_flash {
                if now >= until {
                    ag.card_flash = None;
                    ag.window.needs_redraw = true;
                }
            }
            if let Some(until) = ag.voice_flash {
                if now >= until {
                    ag.voice_flash = None;
                    ag.window.needs_redraw = true;
                }
            }
            if let Some(cu) = &mut ag.config_ui {
                if let Some(until) = cu.saved_flash_until {
                    if now >= until {
                        cu.saved_flash_until = None;
                        ag.window.needs_redraw = true;
                    }
                }
            }
            if let Some(rep) = &mut ag.repeat_state {
                if now >= rep.next_fire_at {
                    fire_agent_action = Some(rep.action.clone());
                    rep.next_fire_at = now + agent_rep_interval;
                }
            }
        }
        if let Some(act) = fire_agent_action {
            self.run_external_action(&act, conn);
        }

        // 4b. 检查九宫格长按滑选气泡弹出、退格连发与英文连按超时上屏
        self.tick_nine_grid_timers(now, conn, qh);

        // 4c. 推进虚拟触控板外部指针聚拢信标与待机停泊环定时状态
        self.tick_cursor_beacon_timers(now);

        // 5. 检查智能情境环状轮盘闪烁、防误删护盾到期、配置保存提示及权限恢复自检
        if let Some(cb) = &mut self.context_bar_state {
            if let Some((_, until)) = cb.flash {
                if now >= until {
                    cb.flash = None;
                    cb.window.needs_redraw = true;
                }
            }
        }
        if let Some(st) = &mut self.settings_state {
            if let Some(until) = st.saved_flash_until {
                if now >= until {
                    st.saved_flash_until = None;
                    st.window.needs_redraw = true;
                }
            }
        }
        let mut restore_grab_pills = false;
        if let Some(hb) = &mut self.home_bar_state {
            if let Some(until) = hb.flash_until {
                if now >= until {
                    hb.flash_until = None;
                    hb.visual.hold_triggered = false;
                    hb.visual.wake_hint = false;
                    if !hb.visual.active {
                        hb.visual.badge_text.clear();
                        restore_grab_pills = true;
                    }
                    hb.window.needs_redraw = true;
                }
            }
        }
        if restore_grab_pills {
            for slot in &mut self.home_bar_grabs {
                if slot.hidden_during_drag {
                    slot.hidden_during_drag = false;
                    slot.window.needs_redraw = true;
                }
            }
        }
        let mut need_ctx_poll = false;
        if let Some(until) = self.context_engine.undo_delete_until {
            if now >= until {
                self.context_engine.clear_undo_delete_shield();
                need_ctx_poll = true;
            }
        }
        if let Some(until) = self.pending_context_refresh_at {
            if now >= until {
                self.pending_context_refresh_at = None;
                need_ctx_poll = true;
            }
        }
        #[cfg(target_os = "macos")]
        if self.config.smart_context.enabled
            && !self.context_engine.last_snapshot.ax_trusted
            && now.duration_since(self.last_ax_recheck) >= Duration::from_millis(1500)
        {
            self.last_ax_recheck = now;
            need_ctx_poll = true;
        }
        if need_ctx_poll {
            self.context_ui_dirty = false;
            self.refresh_platform_context(qh);
        } else if self.context_ui_dirty {
            self.context_ui_dirty = false;
            self.sync_context_ui(qh);
        }

        // 5b. 检查后台自动更新状态变更（同步系统顶栏/托盘菜单文案并重绘设置面板）
        if self.updater.take_ui_dirty() {
            let st_snap = self.updater.status();
            let lbl = st_snap.tray_menu_label();
            if lbl != self.last_tray_update_label {
                self.last_tray_update_label = lbl.clone();
                Self::sync_platform_tray_update_label(&lbl);
            }

            if let Some(st) = &mut self.settings_state {
                st.window.needs_redraw = true;
            }
        }

        // 6. 检查悬浮球闲置半透明
        if !self.is_idle_dimmed
            && !self.has_any_open_panel()
            && self.radial_state.is_none()
            && self.context_bar_state.is_none()
            && !self.context_engine.last_snapshot.touch_select_armed
            && matches!(self.ball_gesture, BallGesture::Idle)
            && now.duration_since(self.last_activity)
                >= Duration::from_millis(self.config.idle_timeout_ms)
        {
            self.is_idle_dimmed = true;
            if let Some(bw) = &mut self.ball_win {
                bw.needs_redraw = true;
            }
            if let Some(hb) = &mut self.home_bar_state {
                hb.visual.dimmed = true;
                hb.window.needs_redraw = true;
            }
            for slot in &mut self.home_bar_grabs {
                slot.window.needs_redraw = true;
            }
        }

        #[cfg(target_os = "macos")]
        self.commit_mac_panel_positions(qh);
        #[cfg(target_os = "linux")]
        if let Some(bw) = &mut self.ball_win {
            bw.commit_pending_move();
        }
        if let Some(cb) = &mut self.context_bar_state {
            cb.window.commit_pending_move();
        }
        #[cfg(target_os = "linux")]
        if let Some(tp) = &mut self.trackpad_state {
            tp.window.commit_pending_move();
        }
        if let Some(kb) = &mut self.keyboard_state {
            kb.window.commit_pending_move();
        }
        if let Some(ng) = &mut self.nine_grid_state {
            ng.window.commit_pending_move();
        }
        if let Some(ag) = &mut self.agent_state {
            ag.window.commit_pending_move();
        }
        if let Some(st) = &mut self.settings_state {
            st.window.commit_pending_move();
        }
        if let Some(sh) = &mut self.selection_handles_state {
            sh.start_win.commit_pending_move();
            sh.end_win.commit_pending_move();
        }
        for slot in &mut self.home_bar_grabs {
            slot.window.commit_pending_move();
        }
        if let Some(hb) = &mut self.home_bar_state {
            hb.window.commit_pending_move();
        }
        if let Some(cb) = &mut self.cursor_beacon_state {
            cb.window.commit_pending_move();
        }
        self.render_dirty_surfaces(qh);
        let _ = conn.flush();
    }

    fn for_each_window_mut(&mut self, mut visit: impl FnMut(&mut LayerWindow)) {
        if let Some(window) = &mut self.ball_win {
            visit(window);
        }
        if let Some(window) = &mut self.radial_state {
            visit(&mut window.window);
        }
        if let Some(window) = &mut self.trackpad_state {
            visit(&mut window.window);
        }
        if let Some(window) = &mut self.keyboard_state {
            visit(&mut window.window);
        }
        if let Some(window) = &mut self.nine_grid_state {
            visit(&mut window.window);
        }
        if let Some(window) = &mut self.agent_state {
            visit(&mut window.window);
        }
        if let Some(window) = &mut self.settings_state {
            visit(&mut window.window);
        }
        if let Some(window) = &mut self.context_bar_state {
            visit(&mut window.window);
        }
        if let Some(handles) = &mut self.selection_handles_state {
            visit(&mut handles.start_win);
            visit(&mut handles.end_win);
        }
        for slot in &mut self.home_bar_grabs {
            visit(&mut slot.window);
        }
        if let Some(window) = &mut self.home_bar_state {
            visit(&mut window.window);
        }
        if let Some(window) = &mut self.cursor_beacon_state {
            visit(&mut window.window);
        }
        #[cfg(target_os = "macos")]
        for window in &mut self.mac_deferred_destroy_windows {
            visit(window);
        }
    }

    pub fn render_dirty_surfaces(&mut self, qh: &QueueHandle<Self>) {
        #[cfg(target_os = "linux")]
        let Some(shm) = self.shm.clone() else {
            return;
        };
        #[cfg(target_os = "macos")]
        let shm: RenderShm = ();
        // 每批输入只同步一次。新浮层在首帧继承设置，取消拖动时自动回到已保存值。
        let transparency = self
            .settings_state
            .as_ref()
            .and_then(SettingsState::transparency_preview)
            .unwrap_or(self.config.theme.global_transparency_percent);
        self.for_each_window_mut(|window| window.set_transparency(transparency));

        let scale = self.output_scale.max(1);
        let mouse_open = self.is_panel_open(ModeId::Mouse);
        let kb_open = self.is_panel_open(ModeId::Keyboard);
        let agent_open = self.is_panel_open(ModeId::Agent);
        let open_list = self.open_panels();

        if let Some(bw) = &mut self.ball_win {
            if bw.needs_redraw && bw.configured {
                let pressed = !matches!(self.ball_gesture, BallGesture::Idle)
                    || self.radial_state.is_some();
                let select_armed = self.context_engine.last_snapshot.touch_select_armed;
                let opacity = if self.is_idle_dimmed
                    && !pressed
                    && !select_armed
                    && !self.quick_ring_open
                    && open_list.is_empty()
                {
                    self.config.idle_opacity.clamp(0.15, 1.0)
                } else {
                    1.0
                };
                let diameter = self.config.ball_diameter as f32;
                let multi_panel = !select_armed && open_list.len() >= 2;
                let mode = if !select_armed && open_list.len() == 1 {
                    open_list[0]
                } else {
                    ModeId::Ball
                };
                let status_active = (mouse_open && self.input_engine.drag_locked)
                    || (kb_open
                        && self
                            .keyboard_state
                            .as_ref()
                            .map(|kb| kb.modifiers.has_any_active())
                            .unwrap_or(false));
                let palette = self.palette;
                let orb_vis = if self.quick_ring_open && self.context_engine.ring.is_none() {
                    BallOrbVisual {
                        center_icon: Some('✦'),
                        tint: Some(ContextThemeTint::Content),
                        badge_text: None,
                        badge_clickable_to_expand: false,
                    }
                } else {
                    self.context_engine.orb_visual.clone()
                };
                let font = &self.font;
                bw.render_with(&shm, qh, scale, |pixmap, s| {
                    draw_ball(
                        pixmap,
                        s,
                        diameter,
                        mode,
                        multi_panel,
                        pressed,
                        status_active,
                        opacity,
                        Some(&orb_vis),
                        &palette,
                        font,
                    );
                });
            }
        }

        if let Some(cb) = &mut self.context_bar_state {
            if cb.window.needs_redraw && cb.window.configured && !cb.window.configure_inflight {
                let layout = cb.layout.clone();
                let model = cb.model.clone();
                let hovered_idx = cb.hovered_idx;
                let pressed_idx = cb.pressed_idx;
                let flashing_idx = cb.flash.map(|(idx, _)| idx);
                let voice_active = self.voice_tap_recording || cb.voice_touch_id.is_some();
                let text_dir = self.config.radial.normalized_text_direction();
                let palette = self.palette;
                let font = &self.font;
                cb.window.render_with(&shm, qh, scale, |pixmap, s| match &layout {
                    ContextOverlayLayout::Ring(ring_layout) => {
                        draw_context_ring(
                            pixmap,
                            s,
                            ring_layout,
                            &model,
                            hovered_idx,
                            pressed_idx,
                            flashing_idx,
                            voice_active,
                            text_dir,
                            &palette,
                            font,
                        );
                    }
                    ContextOverlayLayout::PillBar(pill_layout) => {
                        draw_context_pill_bar(
                            pixmap,
                            s,
                            pill_layout,
                            &model,
                            hovered_idx,
                            pressed_idx,
                            flashing_idx,
                            voice_active,
                            &palette,
                            font,
                        );
                    }
                });
            }
        }

        if let Some(rs) = &mut self.radial_state {
            if rs.window.needs_redraw && rs.window.configured {
                let layout = rs.layout.clone();
                let items = rs.items.clone();
                let active = rs.active_sector;
                let checked = rs.checked_sector;
                let sticky = rs.sticky;
                let text_dir = self.config.radial.normalized_text_direction();
                let palette = self.palette;
                let font = &self.font;
                rs.window.render_with(&shm, qh, scale, |pixmap, s| {
                    draw_radial_menu(
                        pixmap, s, &layout, &items, active, checked, sticky, text_dir, &palette,
                        font,
                    );
                });
            }
        }

        if let Some(tp) = &mut self.trackpad_state {
            #[cfg(target_os = "macos")]
            if tp.touch_indicator.is_some() || tp.window.needs_redraw {
                let (x, y) = tp.touch_indicator.unwrap_or_default();
                let s = tp.touch_indicator.map_or(0.0, |_| tp.zones.scale as f32);
                let c = self.palette.accent;
                unsafe {
                    crate::macos::gg_macos_trackpad_contact(tp.window.handle, x, y, s, c.r, c.g, c.b);
                }
            }
            if tp.window.needs_redraw && tp.window.configured && !tp.window.configure_inflight {
                let zones = tp.zones;
                let shortcuts = &self.config.trackpad.shortcuts;
                let feedback = TrackpadShortcutFeedback {
                    pressed: tp
                        .touches
                        .values()
                        .map(|p| p.zone)
                        .find(|hit| hit.is_shortcut()),
                    #[cfg(target_os = "macos")]
                    screenshot: tp.screenshot.map(|s| s.hint),
                    #[cfg(target_os = "linux")]
                    screenshot: None,
                };
                let left_held = self.input_engine.left_pressed;
                let drag_locked = self.input_engine.drag_locked;
                let right_flash = tp.right_flash_until.is_some();
                let voice_active = self.voice_tap_recording
                    || tp.voice_touch_id.is_some()
                    || tp.voice_flash_until.is_some();
                #[cfg(target_os = "linux")]
                let indicator = tp.touch_indicator;
                #[cfg(target_os = "macos")]
                let indicator = None;
                let resizing = tp.resize_grab.is_some();
                let palette = self.palette;
                let font = &self.font;
                tp.window.render_with(&shm, qh, scale, |pixmap, s| {
                    draw_trackpad(
                        pixmap,
                        s,
                        &zones,
                        shortcuts,
                        feedback,
                        left_held,
                        drag_locked,
                        right_flash,
                        voice_active,
                        indicator,
                        resizing,
                        kb_open,
                        agent_open,
                        &palette,
                        font,
                    );
                });
            }
        }

        if let Some(kb) = &mut self.keyboard_state {
            if kb.window.needs_redraw && kb.window.configured && !kb.window.configure_inflight {
                let mut pressed_keys = [false; 87];
                for pt in kb.touches.values() {
                    if let KeyboardHit::Key(idx) = pt.hit {
                        if idx < 87 {
                            pressed_keys[idx] = true;
                        }
                    }
                }
                let layout = kb.layout.clone();
                let shortcuts = &self.config.keyboard.shortcuts;
                let flashing = kb.shortcut_flash.map(|(idx, _)| idx);
                let modifiers = kb.modifiers.clone();
                let resizing = kb.resize_grab.is_some();
                let palette = self.palette;
                let font = &self.font;
                kb.window.render_with(&shm, qh, scale, |pixmap, s| {
                    draw_keyboard(
                        pixmap,
                        s,
                        &layout,
                        shortcuts,
                        &pressed_keys,
                        flashing,
                        &modifiers,
                        resizing,
                        mouse_open,
                        agent_open,
                        &palette,
                        font,
                    );
                });
            }
        }

        if let (Some(ng), Some(eng)) = (&mut self.nine_grid_state, &self.t9_engine) {
            if ng.window.needs_redraw && ng.window.configured && !ng.window.configure_inflight {
                let layout = ng.layout.clone();
                let gesture = ng.gesture.clone();
                let resizing = ng.resize_grab.is_some();
                let palette = self.palette;
                let font = &self.font;
                ng.window.render_with(&shm, qh, scale, |pixmap, s| {
                    draw_nine_grid(
                        pixmap,
                        s,
                        &layout,
                        eng,
                        &gesture,
                        resizing,
                        kb_open,
                        agent_open,
                        mouse_open,
                        &palette,
                        font,
                    );
                });
            }
        }

        if let Some(ag) = &mut self.agent_state {
            if ag.window.needs_redraw && ag.window.configured && !ag.window.configure_inflight {
                let layout = ag.layout.clone();
                let flashing = ag.card_flash.map(|(idx, _)| idx);
                let voice_flash =
                    self.voice_tap_recording || ag.voice_flash.is_some() || ag.voice_touch_id.is_some();
                let scroll_ind = ag.scroll_indicator_y;
                let resizing = ag.resize_grab.is_some();
                let palette = self.palette;
                let font = &self.font;
                if let Some(cu) = ag.config_ui.clone() {
                    let agent_cfg = self.config.agent.clone();
                    let cfg_layout = ConfigUiLayout::compute(&agent_cfg, &cu, &layout);
                    ag.window.render_with(&shm, qh, scale, |pixmap, s| {
                        draw_agent_config(
                            pixmap,
                            s,
                            &layout,
                            &cfg_layout,
                            &agent_cfg,
                            &cu,
                            voice_flash,
                            kb_open,
                            mouse_open,
                            &palette,
                            font,
                        );
                    });
                } else {
                    let mut pressed_cards = vec![false; layout.cards.len()];
                    for pt in ag.touches.values() {
                        if let AgentHit::Card(idx) = pt.hit {
                            if let Some(slot) = pressed_cards.get_mut(idx) {
                                *slot = true;
                            }
                        }
                    }
                    let inline_edit = ag.inline_edit_mode;
                    ag.window.render_with(&shm, qh, scale, |pixmap, s| {
                        draw_agent_pad_ext(
                            pixmap,
                            s,
                            &layout,
                            &pressed_cards,
                            flashing,
                            voice_flash,
                            scroll_ind,
                            resizing,
                            inline_edit,
                            kb_open,
                            mouse_open,
                            &palette,
                            font,
                        );
                    });
                }
            }
        }

        if let Some(st) = &mut self.settings_state {
            if st.window.needs_redraw && st.window.configured {
                let layout = st.layout.clone();
                st.view.global_transparency_percent = transparency;
                let view = st.view.clone();
                let smart_cfg = self.config.smart_context.clone();
                let restore_last = self.config.restore_last_mode;
                let auto_upd = self.config.auto_check_updates;
                let upd_status = self.updater.status();
                let tap_mode = self.config.ball_tap_mode.clone();
                let saved_flash = st.saved_flash_until.is_some();
                let front_hint = if !self.context_engine.last_snapshot.is_finder
                    && !self.context_engine.last_snapshot.app_name.trim().is_empty()
                {
                    Some(self.context_engine.last_snapshot.app_name.clone())
                } else {
                    None
                };
                let palette = self.palette;
                let font = &self.font;
                st.window.render_with(&shm, qh, scale, |pixmap, s| {
                    draw_settings(
                        pixmap,
                        s,
                        &layout,
                        &view,
                        &smart_cfg,
                        mouse_open,
                        kb_open,
                        agent_open,
                        restore_last,
                        auto_upd,
                        &upd_status,
                        &tap_mode,
                        front_hint.as_deref(),
                        saved_flash,
                        &palette,
                        font,
                    );
                });
            }
        }

        if let Some(sh) = &mut self.selection_handles_state {
            let drag_state = sh.dragging_start;
            if sh.start_win.needs_redraw && sh.start_win.configured {
                let active = drag_state == Some(true);
                sh.start_win.render_with(&shm, qh, scale, |pixmap, s| {
                    draw_selection_teardrop(pixmap, s, true, active);
                });
            }
            if sh.end_win.needs_redraw && sh.end_win.configured {
                let active = drag_state == Some(false);
                sh.end_win.render_with(&shm, qh, scale, |pixmap, s| {
                    draw_selection_teardrop(pixmap, s, false, active);
                });
            }
        }

        for slot in &mut self.home_bar_grabs {
            if slot.window.needs_redraw && slot.window.configured {
                let show_pill = self.config.edge_gesture.show_home_bar;
                let hidden_drag = slot.hidden_during_drag;
                let dimmed = self.is_idle_dimmed;
                let idle_op = self.config.idle_opacity.clamp(0.15, 1.0);
                slot.window.render_with(&shm, qh, scale, |pixmap, s| {
                    draw_home_bar_grab_pill(
                        pixmap,
                        s,
                        show_pill,
                        hidden_drag,
                        dimmed,
                        idle_op,
                        transparency,
                    );
                });
            }
        }

        if let Some(hb) = &mut self.home_bar_state {
            if hb.window.needs_redraw && hb.window.configured {
                let vis = hb.visual.clone();
                let idle_op = self.config.idle_opacity.clamp(0.15, 1.0);
                let palette = self.palette;
                let font = &self.font;
                hb.window.render_with(&shm, qh, scale, |pixmap, s| {
                    draw_home_bar(pixmap, s, &vis, idle_op, &palette, font);
                });
            }
        }

        if let Some(cb) = &mut self.cursor_beacon_state {
            if cb.window.needs_redraw && cb.window.configured && !cb.window.configure_inflight {
                let vis = cb.visual;
                if !vis.is_visible() {
                    #[cfg(target_os = "macos")]
                    {
                        cb.window.clear_visual_contents_macos();
                        cb.window.needs_redraw = false;
                    }
                    #[cfg(target_os = "linux")]
                    {
                        let palette = self.palette;
                        cb.window.render_with(&shm, qh, scale, |pixmap, s| {
                            draw_cursor_beacon(pixmap, s, &vis, &palette);
                        });
                    }
                    cb.visual_cleared = true;
                } else {
                    let palette = self.palette;
                    cb.window.render_with(&shm, qh, scale, |pixmap, s| {
                        draw_cursor_beacon(pixmap, s, &vis, &palette);
                    });
                    cb.visual_cleared = false;
                }
            }
        }
    }

    fn open_radial_menu(&mut self, qh: &QueueHandle<Self>, sticky: bool) {
        let items = self.config.radial.items.clone();
        self.open_radial_menu_with_items(qh, sticky, items, None, self.config.radial.outer_radius);
    }

    fn open_radial_menu_with_items(
        &mut self,
        qh: &QueueHandle<Self>,
        sticky: bool,
        items: Vec<RadialItemConfig>,
        checked_sector: Option<usize>,
        outer_radius: f32,
    ) {
        if items.is_empty() {
            self.close_radial_menu();
            return;
        }
        // 全局快捷轮盘展开期间临时收起智能感应环/快捷圆环，彻底杜绝双环重叠
        self.quick_ring_open = false;
        self.quick_ring_anchor = None;
        self.last_ball_tap_at = None;
        self.dismiss_context_bar();

        let Some(bw) = &self.ball_win else {
            return;
        };
        let bhalf = self.ball_surface_size() as f32 * 0.5;
        let bcx = bw.pos.active_x as f32 + bhalf;
        let bcy = bw.pos.active_y as f32 + bhalf;

        let layout = RadialLayout::compute(
            bcx,
            bcy,
            self.screen_w,
            self.screen_h,
            self.config.radial.inner_radius,
            outer_radius,
            items.len(),
        );

        // 长按按住滑动期间（!sticky），触点抓取在底层浮球/感应环窗口上，轮盘在 orderFront 前即设为点击穿透
        let Some(win) = self.create_overlay_window_with_input(
            SurfaceRole::Radial,
            "gesturegear-radial",
            qh,
            layout.surf_x,
            layout.surf_y,
            layout.surf_w,
            layout.surf_h,
            !sticky,
        ) else {
            return;
        };

        self.radial_state = Some(RadialMenuState {
            window: win,
            layout,
            items,
            active_sector: None,
            checked_sector,
            sticky,
        });
        if let Some(bw_mut) = &mut self.ball_win {
            bw_mut.needs_redraw = true;
        }
    }

    /// 构建二级「选择布局」菜单：优先使用 radial.layout_items（或向后兼容的 radial.mode_items），
    /// 留空则自动生成单面板 + 多面板同屏平铺预设（如 Agent+87、触控+Agent、触控+87、全展开）。
    pub fn build_layout_picker_items(&self) -> Vec<RadialItemConfig> {
        let configured_source = if !self.config.radial.layout_items.is_empty() {
            &self.config.radial.layout_items
        } else {
            &self.config.radial.mode_items
        };

        let mut items = Vec::new();
        for item in configured_source {
            match parse_layout_action(&item.action) {
                Some(LayoutAction::Apply { panels, .. }) => {
                    if !panels.is_empty() && panels.iter().all(|m| self.modes.contains(*m)) {
                        items.push(item.clone());
                    }
                }
                Some(LayoutAction::Collapse) => {
                    items.push(item.clone());
                }
                None => {}
            }
        }

        if items.is_empty() {
            for (label, action) in default_layout_presets(self.modes.enabled_modes()) {
                items.push(RadialItemConfig { label, action });
            }
        }
        items
    }

    fn compute_checked_layout_sector(&self, items: &[RadialItemConfig]) -> Option<usize> {
        if !self.has_any_open_panel() {
            return items.iter().position(|it| {
                matches!(parse_layout_action(&it.action), Some(LayoutAction::Collapse))
            });
        }
        let open = self.open_panels();
        let cur_key = self
            .active_layout_key
            .clone()
            .unwrap_or_else(|| canonical_layout_key(&open));

        if let Some(idx) = items.iter().position(|it| {
            matches!(
                parse_layout_action(&it.action),
                Some(LayoutAction::Apply { key, .. }) if key == cur_key
            )
        }) {
            return Some(idx);
        }

        items.iter().position(|it| {
            matches!(
                parse_layout_action(&it.action),
                Some(LayoutAction::Apply { panels, .. }) if panels == open
            )
        })
    }

    fn open_layout_picker(&mut self, qh: &QueueHandle<Self>) {
        let items = self.build_layout_picker_items();
        let checked = self.compute_checked_layout_sector(&items);
        let outer_r = if items.len() >= 7 {
            self.config.radial.outer_radius.max(154.0)
        } else {
            self.config.radial.outer_radius
        };
        self.open_radial_menu_with_items(qh, true, items, checked, outer_r);
    }

    fn is_layout_picker_action(action: &str) -> bool {
        matches!(
            action.trim().to_ascii_lowercase().as_str(),
            "layouts"
                | "layout"
                | "layout_menu"
                | "layout_picker"
                | "switch_layout"
                | "modes"
                | "switch_mode"
                | "mode_menu"
                | "mode_picker"
        )
    }

    fn dispatch_radial_action(
        &mut self,
        action: &str,
        conn: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        let act = action.trim();
        if act.starts_with("ctx:") {
            self.execute_context_action(act, conn, qh);
            return;
        }
        if Self::is_layout_picker_action(act) {
            self.open_layout_picker(qh);
            return;
        }
        if let Some(layout_act) = parse_layout_action(act) {
            match layout_act {
                LayoutAction::Collapse => {
                    self.collapse_all_panels();
                }
                LayoutAction::Apply { key, panels } => {
                    let enabled: Vec<ModeId> = panels
                        .into_iter()
                        .filter(|m| self.modes.contains(*m))
                        .collect();
                    if enabled.is_empty() {
                        eprintln!(
                            "[gesturegear] 布局 {} 中的面板未在 modes 中启用，已忽略",
                            key
                        );
                    } else {
                        self.apply_layout(&key, &enabled, qh);
                    }
                }
            }
            return;
        }
        if matches!(
            act.to_ascii_lowercase().as_str(),
            "quit" | "exit" | "quit_app"
        ) {
            self.running = false;
            return;
        }
        if matches!(
            act.to_ascii_lowercase().as_str(),
            "settings" | "setting" | "preferences" | "config"
        ) {
            self.open_settings_window(qh);
            return;
        }
        if matches!(
            act.to_ascii_lowercase().as_str(),
            "mission_control" | "window_switcher" | "windows" | "window_list"
        ) {
            self.trigger_mission_control();
            return;
        }
        if matches!(act.to_ascii_lowercase().as_str(), "app_expose") {
            self.trigger_app_expose();
            return;
        }
        if matches!(act.to_ascii_lowercase().as_str(), "voice" | "voice_input")
            && self.is_voice_tap_mode()
        {
            let _ = self.trigger_voice_down(conn, qh);
            return;
        }
        if act.starts_with("ctx:") {
            self.execute_context_action(act, conn, qh);
            return;
        }
        self.run_external_action(act, conn);
    }

    fn close_radial_menu(&mut self) {
        if self.radial_state.take().is_some() {
            self.context_ui_dirty = true;
            if let Some(bw) = &mut self.ball_win {
                bw.needs_redraw = true;
            }
        }
    }

    pub fn measure_panel_size(&self, mode: ModeId, desired_scale: f32) -> (f32, u32, u32) {
        match mode {
            ModeId::Mouse => {
                let show_kb = self.modes.contains(ModeId::Keyboard);
                let show_t9 = self.modes.contains(ModeId::NineGrid);
                let show_ag = self.modes.contains(ModeId::Agent);
                let s = TrackpadZones::clamp_scale_for_screen(
                    &self.config.trackpad,
                    desired_scale,
                    self.screen_w,
                    self.screen_h,
                );
                let z = TrackpadZones::compute_all_switches(
                    &self.config.trackpad,
                    s,
                    show_kb,
                    show_t9,
                    self.is_panel_open(ModeId::NineGrid),
                    show_ag,
                );
                (s, z.width.round() as u32, z.height.round() as u32)
            }
            ModeId::Keyboard => {
                let sc_count = self.config.keyboard.shortcuts.len();
                let show_mouse = self.modes.contains(ModeId::Mouse);
                let show_ag = self.modes.contains(ModeId::Agent);
                let show_t9 = self.modes.contains(ModeId::NineGrid);
                let s = KeyboardLayout::clamp_scale_for_screen(
                    desired_scale,
                    self.screen_w,
                    self.screen_h,
                    sc_count,
                    show_mouse,
                );
                let l = KeyboardLayout::compute(s, sc_count, show_mouse)
                    .with_agent_switch(show_ag)
                    .with_nine_grid_switch(show_t9, self.is_panel_open(ModeId::NineGrid))
                    .with_settings(true);
                (s, l.width, l.height)
            }
            ModeId::NineGrid => {
                let s = NineGridLayout::clamp_scale_for_screen(
                    desired_scale,
                    self.screen_w,
                    self.screen_h,
                );
                let w = ((crate::nine_grid::T9_BASE_W * (s as f64)).round() as u32).max(220);
                let h = ((crate::nine_grid::T9_BASE_H * (s as f64)).round() as u32).max(260);
                (s, w, h)
            }
            ModeId::Agent => {
                let show_kb = self.modes.contains(ModeId::Keyboard);
                let show_t9 = self.modes.contains(ModeId::NineGrid);
                let show_mouse = self.modes.contains(ModeId::Mouse);
                let p_count = self.config.agent.profiles.len().max(1);
                let pidx = self.persist.agent_profile_idx.unwrap_or(0).min(p_count - 1);
                let s = AgentPadLayout::clamp_scale_for_screen(
                    &self.config.agent,
                    desired_scale,
                    self.screen_w,
                    self.screen_h,
                );
                let l = AgentPadLayout::compute_full(
                    &self.config.agent,
                    s,
                    pidx,
                    show_kb,
                    show_t9,
                    self.is_panel_open(ModeId::NineGrid),
                    show_mouse,
                );
                (s, l.width, l.height)
            }
            ModeId::Ball => (1.0, 0, 0),
        }
    }

    fn configured_base_scale(&self, mode: ModeId) -> f32 {
        match mode {
            ModeId::Mouse => self.config.trackpad.scale,
            ModeId::Keyboard => self.config.keyboard.scale,
            ModeId::NineGrid => self.config.nine_grid.scale,
            ModeId::Agent => self.config.agent.scale,
            ModeId::Ball => 1.0,
        }
    }

    fn min_panel_scale(mode: ModeId) -> f32 {
        match mode {
            ModeId::Mouse => TRACKPAD_MIN_SCALE,
            ModeId::Keyboard => KB_MIN_SCALE,
            ModeId::NineGrid => T9_MIN_SCALE,
            ModeId::Agent => AGENT_MIN_SCALE,
            ModeId::Ball => 1.0,
        }
    }

    fn single_panel_near_ball_pos(&self, w: u32, h: u32, fallback_rx: i32, fallback_by: i32) -> (i32, i32) {
        if let Some(bw) = &self.ball_win {
            let bx = bw.pos.active_x;
            let by = bw.pos.active_y;
            let bsize = self.ball_surface_size() as i32;
            let px = if bx > (self.screen_w as i32) / 2 {
                bx - w as i32 - 14
            } else {
                bx + bsize + 14
            };
            let py = by - (h as i32) / 3;
            self.clamp_rect_pos(px, py, w as i32, h as i32)
        } else {
            self.clamp_rect_pos(
                (self.screen_w as i32 - w as i32 - fallback_rx).max(6),
                (self.screen_h as i32 - h as i32 - fallback_by).max(6),
                w as i32,
                h as i32,
            )
        }
    }

    fn try_fit_single_row(
        &self,
        row: &[ModeId],
        min_factor: f32,
        gap: i32,
        margin_bottom: i32,
    ) -> Option<SavedLayoutGeometry> {
        let avail_w = self.screen_w.saturating_sub(20).max(180);
        let avail_h = self.screen_h.saturating_sub(10 + margin_bottom as u32).max(140);
        let gaps = (row.len().saturating_sub(1) as u32) * (gap as u32);

        let mut factor = 1.0f32;
        for _ in 0..6 {
            let mut sum_w = 0u32;
            let mut max_h = 0u32;
            let mut any_can_shrink = false;
            for &m in row {
                let (s, w, h) = self.measure_panel_size(m, self.configured_base_scale(m) * factor);
                sum_w += w;
                max_h = max_h.max(h);
                if s > Self::min_panel_scale(m) + 0.004 {
                    any_can_shrink = true;
                }
            }
            let full_w = sum_w + gaps;
            if (full_w <= avail_w && max_h <= avail_h) || !any_can_shrink {
                break;
            }
            let rw = (avail_w.saturating_sub(gaps).max(1) as f32) / (sum_w.max(1) as f32);
            let rh = (avail_h.max(1) as f32) / (max_h.max(1) as f32);
            let step = rw.min(rh);
            if step >= 0.999 {
                break;
            }
            factor *= step * 0.99;
        }

        if factor < min_factor {
            return None;
        }

        let mut measured = Vec::with_capacity(row.len());
        let mut sum_w = 0u32;
        let mut max_h = 0u32;
        for &m in row {
            let (s, w, h) = self.measure_panel_size(m, self.configured_base_scale(m) * factor);
            sum_w += w;
            max_h = max_h.max(h);
            measured.push((m, s, w, h));
        }
        let full_w = sum_w + gaps;
        if full_w > self.screen_w.saturating_sub(12) || max_h > self.screen_h.saturating_sub(12) {
            return None;
        }

        let mut cur_x = ((self.screen_w as i32 - full_w as i32) / 2).max(6);
        let bottom_y = (self.screen_h as i32 - margin_bottom)
            .max(6 + max_h as i32)
            .min(self.screen_h as i32 - 6);

        let mut geom = SavedLayoutGeometry::default();
        for (m, s, w, h) in measured {
            let y = (bottom_y - h as i32).max(6);
            geom.set(m, PanelPlacement { x: cur_x, y, scale: s });
            cur_x += w as i32 + gap;
        }
        Some(geom)
    }

    fn try_fit_two_rows(
        &self,
        top_row: &[ModeId],
        bot_row: &[ModeId],
        gap: i32,
        margin_bottom: i32,
    ) -> Option<(f32, SavedLayoutGeometry)> {
        let avail_w = self.screen_w.saturating_sub(20).max(180);
        let avail_h = self.screen_h.saturating_sub(10 + margin_bottom as u32).max(160);
        let top_gaps = (top_row.len().saturating_sub(1) as u32) * (gap as u32);
        let bot_gaps = (bot_row.len().saturating_sub(1) as u32) * (gap as u32);

        let mut factor = 1.0f32;
        for _ in 0..6 {
            let mut top_sum_w = 0u32;
            let mut top_max_h = 0u32;
            let mut bot_sum_w = 0u32;
            let mut bot_max_h = 0u32;
            let mut any_can_shrink = false;

            for &m in top_row {
                let (s, w, h) = self.measure_panel_size(m, self.configured_base_scale(m) * factor);
                top_sum_w += w;
                top_max_h = top_max_h.max(h);
                if s > Self::min_panel_scale(m) + 0.004 {
                    any_can_shrink = true;
                }
            }
            for &m in bot_row {
                let (s, w, h) = self.measure_panel_size(m, self.configured_base_scale(m) * factor);
                bot_sum_w += w;
                bot_max_h = bot_max_h.max(h);
                if s > Self::min_panel_scale(m) + 0.004 {
                    any_can_shrink = true;
                }
            }

            let top_full_w = top_sum_w + top_gaps;
            let bot_full_w = bot_sum_w + bot_gaps;
            let need_w = top_full_w.max(bot_full_w);
            let need_h = top_max_h + (gap as u32) + bot_max_h;

            if (need_w <= avail_w && need_h <= avail_h) || !any_can_shrink {
                break;
            }
            let rw_top = if top_full_w > avail_w {
                (avail_w.saturating_sub(top_gaps).max(1) as f32) / (top_sum_w.max(1) as f32)
            } else {
                1.0
            };
            let rw_bot = if bot_full_w > avail_w {
                (avail_w.saturating_sub(bot_gaps).max(1) as f32) / (bot_sum_w.max(1) as f32)
            } else {
                1.0
            };
            let rh = if need_h > avail_h {
                (avail_h.saturating_sub(gap as u32).max(1) as f32)
                    / ((top_max_h + bot_max_h).max(1) as f32)
            } else {
                1.0
            };
            let step = rw_top.min(rw_bot).min(rh);
            if step >= 0.999 {
                break;
            }
            factor *= step * 0.99;
        }

        let mut top_measured = Vec::with_capacity(top_row.len());
        let mut top_sum_w = 0u32;
        let mut top_max_h = 0u32;
        for &m in top_row {
            let (s, w, h) = self.measure_panel_size(m, self.configured_base_scale(m) * factor);
            top_sum_w += w;
            top_max_h = top_max_h.max(h);
            top_measured.push((m, s, w, h));
        }
        let mut bot_measured = Vec::with_capacity(bot_row.len());
        let mut bot_sum_w = 0u32;
        let mut bot_max_h = 0u32;
        for &m in bot_row {
            let (s, w, h) = self.measure_panel_size(m, self.configured_base_scale(m) * factor);
            bot_sum_w += w;
            bot_max_h = bot_max_h.max(h);
            bot_measured.push((m, s, w, h));
        }

        let top_full_w = top_sum_w + top_gaps;
        let bot_full_w = bot_sum_w + bot_gaps;
        let need_w = top_full_w.max(bot_full_w);
        let need_h = top_max_h + (gap as u32) + bot_max_h;

        if need_w > self.screen_w.saturating_sub(12) || need_h > self.screen_h.saturating_sub(12) {
            return None;
        }

        let bot_start_x = ((self.screen_w as i32 - bot_full_w as i32) / 2).max(6);
        let bottom_y = (self.screen_h as i32 - margin_bottom)
            .max(6 + need_h as i32)
            .min(self.screen_h as i32 - 6);
        let bot_top_y = bottom_y - bot_max_h as i32;
        let top_bottom_y = bot_top_y - gap;

        let ball_on_right = self
            .ball_win
            .as_ref()
            .map(|bw| bw.pos.active_x > (self.screen_w as i32) / 2)
            .unwrap_or(true);
        let raw_top_x = if top_row.len() == 1 && bot_row.len() >= 2 && top_full_w < bot_full_w {
            if ball_on_right {
                bot_start_x
            } else {
                bot_start_x + bot_full_w as i32 - top_full_w as i32
            }
        } else {
            (self.screen_w as i32 - top_full_w as i32) / 2
        };
        let max_top_x = (self.screen_w as i32 - top_full_w as i32 - 6).max(6);
        let mut cur_top_x = raw_top_x.clamp(6, max_top_x);

        let mut geom = SavedLayoutGeometry::default();
        for (m, s, w, h) in top_measured {
            let y = (top_bottom_y - h as i32).max(6);
            geom.set(
                m,
                PanelPlacement {
                    x: cur_top_x,
                    y,
                    scale: s,
                },
            );
            cur_top_x += w as i32 + gap;
        }

        let mut cur_bot_x = bot_start_x;
        for (m, s, w, h) in bot_measured {
            let y = (bottom_y - h as i32).max(6);
            geom.set(
                m,
                PanelPlacement {
                    x: cur_bot_x,
                    y,
                    scale: s,
                },
            );
            cur_bot_x += w as i32 + gap;
        }

        Some((factor, geom))
    }

    fn fit_vertical_stack(&self, stack: &[ModeId], gap: i32, margin_bottom: i32) -> SavedLayoutGeometry {
        let avail_w = self.screen_w.saturating_sub(20).max(180);
        let avail_h = self.screen_h.saturating_sub(12 + margin_bottom as u32).max(160);
        let total_gaps = (stack.len().saturating_sub(1) as u32) * (gap as u32);

        let mut factor = 1.0f32;
        for _ in 0..6 {
            let mut max_w = 0u32;
            let mut sum_h = 0u32;
            let mut any_can_shrink = false;
            for &m in stack {
                let (s, w, h) = self.measure_panel_size(m, self.configured_base_scale(m) * factor);
                max_w = max_w.max(w);
                sum_h += h;
                if s > Self::min_panel_scale(m) + 0.004 {
                    any_can_shrink = true;
                }
            }
            let full_h = sum_h + total_gaps;
            if (max_w <= avail_w && full_h <= avail_h) || !any_can_shrink {
                break;
            }
            let rw = (avail_w as f32) / (max_w.max(1) as f32);
            let rh = (avail_h.saturating_sub(total_gaps).max(1) as f32) / (sum_h.max(1) as f32);
            let step = rw.min(rh);
            if step >= 0.999 {
                break;
            }
            factor *= step * 0.99;
        }

        let mut measured = Vec::with_capacity(stack.len());
        let mut sum_h = 0u32;
        for &m in stack {
            let (s, w, h) = self.measure_panel_size(m, self.configured_base_scale(m) * factor);
            sum_h += h;
            measured.push((m, s, w, h));
        }
        let full_h = sum_h + total_gaps;
        let mut cur_y = (self.screen_h as i32 - margin_bottom - full_h as i32).max(6);

        let mut geom = SavedLayoutGeometry::default();
        for (m, s, w, h) in measured {
            let x = ((self.screen_w as i32 - w as i32) / 2).max(6);
            let (cx, cy) = self.clamp_rect_pos(x, cur_y, w as i32, h as i32);
            geom.set(m, PanelPlacement { x: cx, y: cy, scale: s });
            cur_y = cy + h as i32 + gap;
        }
        geom
    }

    /// 为任意单面板或多面板组合生成首次打开时的零重叠自动平铺布局
    pub fn compute_default_layout_geometry(&self, panels: &[ModeId]) -> SavedLayoutGeometry {
        let canon = canonical_panels(panels);
        let gap = PANEL_GAP;
        let margin_bottom = 18i32;
        let mut geom = SavedLayoutGeometry::default();

        match canon.as_slice() {
            [] => geom,
            [ModeId::Mouse] => {
                let (s, tw, th) = self.measure_panel_size(ModeId::Mouse, self.config.trackpad.scale);
                let (tx, ty) = self.single_panel_near_ball_pos(tw, th, 90, 80);
                geom.set(
                    ModeId::Mouse,
                    PanelPlacement {
                        x: tx,
                        y: ty,
                        scale: s,
                    },
                );
                geom
            }
            [ModeId::Keyboard] => {
                let (s, kw, kh) =
                    self.measure_panel_size(ModeId::Keyboard, self.config.keyboard.scale);
                let kx = ((self.screen_w as i32 - kw as i32) / 2).max(6);
                let ky = (self.screen_h as i32 - kh as i32 - 26).max(6);
                let (cx, cy) = self.clamp_keyboard_pos(kx, ky, kw, kh);
                geom.set(
                    ModeId::Keyboard,
                    PanelPlacement {
                        x: cx,
                        y: cy,
                        scale: s,
                    },
                );
                geom
            }
            [ModeId::NineGrid] => {
                let (s, tw, th) =
                    self.measure_panel_size(ModeId::NineGrid, self.config.nine_grid.scale);
                let (nx, ny) = self.single_panel_near_ball_pos(tw, th, 68, 52);
                geom.set(
                    ModeId::NineGrid,
                    PanelPlacement {
                        x: nx,
                        y: ny,
                        scale: s,
                    },
                );
                geom
            }
            [ModeId::Agent] => {
                let (s, aw, ah) = self.measure_panel_size(ModeId::Agent, self.config.agent.scale);
                let (ax, ay) = self.single_panel_near_ball_pos(aw, ah, 60, 50);
                geom.set(
                    ModeId::Agent,
                    PanelPlacement {
                        x: ax,
                        y: ay,
                        scale: s,
                    },
                );
                geom
            }
            [ModeId::Agent, ModeId::NineGrid] => {
                if let Some(row_geom) = self.try_fit_single_row(
                    &[ModeId::Agent, ModeId::NineGrid],
                    0.70,
                    gap,
                    margin_bottom,
                ) {
                    return row_geom;
                }
                if let Some((_, two_geom)) = self.try_fit_two_rows(
                    &[ModeId::Agent],
                    &[ModeId::NineGrid],
                    gap,
                    margin_bottom,
                ) {
                    return two_geom;
                }
                self.fit_vertical_stack(&[ModeId::Agent, ModeId::NineGrid], gap, margin_bottom)
            }
            [ModeId::Mouse, ModeId::NineGrid] => {
                if let Some(row_geom) = self.try_fit_single_row(
                    &[ModeId::NineGrid, ModeId::Mouse],
                    0.70,
                    gap,
                    margin_bottom,
                ) {
                    return row_geom;
                }
                if let Some((_, two_geom)) = self.try_fit_two_rows(
                    &[ModeId::Mouse],
                    &[ModeId::NineGrid],
                    gap,
                    margin_bottom,
                ) {
                    return two_geom;
                }
                self.fit_vertical_stack(&[ModeId::Mouse, ModeId::NineGrid], gap, margin_bottom)
            }
            [ModeId::NineGrid, ModeId::Keyboard] => {
                if let Some(row_geom) = self.try_fit_single_row(
                    &[ModeId::Keyboard, ModeId::NineGrid],
                    0.70,
                    gap,
                    margin_bottom,
                ) {
                    return row_geom;
                }
                if let Some((_, two_geom)) = self.try_fit_two_rows(
                    &[ModeId::NineGrid],
                    &[ModeId::Keyboard],
                    gap,
                    margin_bottom,
                ) {
                    return two_geom;
                }
                self.fit_vertical_stack(&[ModeId::NineGrid, ModeId::Keyboard], gap, margin_bottom)
            }
            [ModeId::Mouse, ModeId::Agent, ModeId::NineGrid] => {
                if let Some(row_geom) = self.try_fit_single_row(
                    &[ModeId::Agent, ModeId::NineGrid, ModeId::Mouse],
                    0.72,
                    gap,
                    margin_bottom,
                ) {
                    return row_geom;
                }
                if let Some((_, two_geom)) = self.try_fit_two_rows(
                    &[ModeId::Agent],
                    &[ModeId::NineGrid, ModeId::Mouse],
                    gap,
                    margin_bottom,
                ) {
                    return two_geom;
                }
                self.fit_vertical_stack(
                    &[ModeId::Mouse, ModeId::Agent, ModeId::NineGrid],
                    gap,
                    margin_bottom,
                )
            }
            [ModeId::Agent, ModeId::Keyboard] => {
                if let Some(row_geom) = self.try_fit_single_row(
                    &[ModeId::Agent, ModeId::Keyboard],
                    0.72,
                    gap,
                    margin_bottom,
                ) {
                    return row_geom;
                }
                if let Some((_, two_geom)) = self.try_fit_two_rows(
                    &[ModeId::Agent],
                    &[ModeId::Keyboard],
                    gap,
                    margin_bottom,
                ) {
                    return two_geom;
                }
                self.fit_vertical_stack(&[ModeId::Agent, ModeId::Keyboard], gap, margin_bottom)
            }
            [ModeId::Mouse, ModeId::Keyboard] => {
                if let Some(row_geom) = self.try_fit_single_row(
                    &[ModeId::Keyboard, ModeId::Mouse],
                    0.72,
                    gap,
                    margin_bottom,
                ) {
                    return row_geom;
                }
                if let Some((_, two_geom)) = self.try_fit_two_rows(
                    &[ModeId::Mouse],
                    &[ModeId::Keyboard],
                    gap,
                    margin_bottom,
                ) {
                    return two_geom;
                }
                self.fit_vertical_stack(&[ModeId::Mouse, ModeId::Keyboard], gap, margin_bottom)
            }
            [ModeId::Mouse, ModeId::Agent] => {
                if let Some(row_geom) = self.try_fit_single_row(
                    &[ModeId::Agent, ModeId::Mouse],
                    0.72,
                    gap,
                    margin_bottom,
                ) {
                    return row_geom;
                }
                if let Some((_, two_geom)) =
                    self.try_fit_two_rows(&[ModeId::Mouse], &[ModeId::Agent], gap, margin_bottom)
                {
                    return two_geom;
                }
                self.fit_vertical_stack(&[ModeId::Mouse, ModeId::Agent], gap, margin_bottom)
            }
            [ModeId::Mouse, ModeId::Agent, ModeId::Keyboard] => {
                // 宽屏优先尝试底部一字并排 [Agent] [87键] [触控板]
                if let Some(row_geom) = self.try_fit_single_row(
                    &[ModeId::Agent, ModeId::Keyboard, ModeId::Mouse],
                    0.82,
                    gap,
                    margin_bottom,
                ) {
                    return row_geom;
                }
                // 中等屏幕或竖屏平板：比较两套零重叠双层网格，自动择优
                let plan_a = self.try_fit_two_rows(
                    &[ModeId::Agent],
                    &[ModeId::Keyboard, ModeId::Mouse],
                    gap,
                    margin_bottom,
                );
                let plan_b = self.try_fit_two_rows(
                    &[ModeId::Agent, ModeId::Mouse],
                    &[ModeId::Keyboard],
                    gap,
                    margin_bottom,
                );
                match (plan_a, plan_b) {
                    (Some((fa, ga)), Some((fb, gb))) => {
                        if self.screen_w >= self.screen_h {
                            if fb > fa + 0.06 {
                                gb
                            } else {
                                ga
                            }
                        } else if fa > fb + 0.06 {
                            ga
                        } else {
                            gb
                        }
                    }
                    (Some((_, ga)), None) => ga,
                    (None, Some((_, gb))) => gb,
                    (None, None) => self.fit_vertical_stack(
                        &[ModeId::Mouse, ModeId::Agent, ModeId::Keyboard],
                        gap,
                        margin_bottom,
                    ),
                }
            }
            other => self.fit_vertical_stack(other, gap, margin_bottom),
        }
    }

    /// 优先保留输入台原位，重叠时只移动输入台。四周都放不下才缩小它。
    fn place_deck_around_trackpad(
        &self,
        mode: ModeId,
        preferred: PanelPlacement,
        pad: (i32, i32, u32, u32),
    ) -> PanelPlacement {
        let (left, top, pw, ph) = pad;
        let (right, bottom) = (left + pw as i32, top + ph as i32);
        let min_scale = Self::min_panel_scale(mode);
        let mut desired = preferred.scale;
        loop {
            let (scale, w, h) = self.measure_panel_size(mode, desired);
            let (w, h) = (w as i32, h as i32);
            let (x, y) = self.clamp_rect_pos(preferred.x, preferred.y, w, h);
            let overlap = |px: i32, py: i32| {
                ((px + w).min(right) - px.max(left)).max(0)
                    * ((py + h).min(bottom) - py.max(top)).max(0)
            };
            if overlap(x, y) == 0 {
                return PanelPlacement { x, y, scale };
            }

            // 最小缩放下仍放不下时，选择遮挡面积最小的位置。
            let (x, y) = [
                (left - w - PANEL_GAP, y),
                (right + PANEL_GAP, y),
                (x, top - h - PANEL_GAP),
                (x, bottom + PANEL_GAP),
            ]
            .into_iter()
            .map(|(px, py)| self.clamp_rect_pos(px, py, w, h))
            .min_by_key(|&(px, py)| (overlap(px, py), (px - x).abs() + (py - y).abs()))
            .unwrap();
            if overlap(x, y) == 0 || scale <= min_scale {
                return PanelPlacement { x, y, scale };
            }
            desired = (scale - 0.05).max(min_scale);
        }
    }

    /// 将当前打开面板的坐标与缩放持久化到当前激活布局键下（各布局独立记忆互不覆盖）
    fn save_current_layout_geometry(&mut self) {
        let open = self.open_panels();
        if open.is_empty() {
            return;
        }
        let key = self
            .active_layout_key
            .clone()
            .unwrap_or_else(|| canonical_layout_key(&open));
        let entry = self.persist.layouts.entry(key).or_default();

        if let Some(tp) = &self.trackpad_state {
            let p = tp.placement();
            entry.set(ModeId::Mouse, p);
            if open.as_slice() == [ModeId::Mouse] {
                self.persist.trackpad_x = Some(p.x);
                self.persist.trackpad_y = Some(p.y);
                self.persist.trackpad_scale = Some(p.scale);
            }
        }
        if let Some(kb) = &self.keyboard_state {
            if !kb.aux_config_input {
                let p = PanelPlacement {
                    x: kb.window.pos.target_x,
                    y: kb.window.pos.target_y,
                    scale: kb.layout.scale,
                };
                entry.set(ModeId::Keyboard, p);
                if open.as_slice() == [ModeId::Keyboard] {
                    self.persist.keyboard_x = Some(p.x);
                    self.persist.keyboard_y = Some(p.y);
                    self.persist.keyboard_scale = Some(p.scale);
                }
            }
        }
        if let Some(ng) = &self.nine_grid_state {
            let p = PanelPlacement {
                x: ng.window.pos.target_x,
                y: ng.window.pos.target_y,
                scale: ng.layout.scale,
            };
            entry.set(ModeId::NineGrid, p);
            if open.as_slice() == [ModeId::NineGrid] {
                self.persist.nine_grid_x = Some(p.x);
                self.persist.nine_grid_y = Some(p.y);
                self.persist.nine_grid_scale = Some(p.scale);
            }
        }
        if let Some(ag) = &self.agent_state {
            let saved_scale = ag
                .config_ui
                .as_ref()
                .map(|c| c.pre_config_scale)
                .unwrap_or(ag.layout.scale);
            let p = PanelPlacement {
                x: ag.window.pos.target_x,
                y: ag.window.pos.target_y,
                scale: saved_scale,
            };
            entry.set(ModeId::Agent, p);
            if open.as_slice() == [ModeId::Agent] {
                self.persist.agent_x = Some(p.x);
                self.persist.agent_y = Some(p.y);
                self.persist.agent_scale = Some(p.scale);
            }
        }
        self.persist.save();
    }

    /// 收起当前所有打开的面板回到悬浮球态（保留 persist.last_layout 以便再次单击悬浮球一键恢复整套平铺布局）
    pub fn collapse_all_panels(&mut self) {
        self.secure_auto_switched_from_nine_grid = false;
        self.release_trackpad_voice(None);
        let had_mouse = self.trackpad_state.take().is_some();
        let had_kb = self.keyboard_state.take().is_some();
        if self.nine_grid_state.take().is_some() {
            if let Some(eng) = &mut self.t9_engine {
                eng.clear_composition();
            }
        }
        let had_agent = if self.agent_state.is_some() {
            if self
                .agent_state
                .as_ref()
                .and_then(|ag| ag.config_ui.as_ref())
                .is_some()
            {
                let mut changed = false;
                if let Some(ag) = &mut self.agent_state {
                    if let Some(cu) = &mut ag.config_ui {
                        changed = cu.commit_edit(&mut self.config.agent);
                    }
                }
                if changed {
                    self.save_config_file();
                }
            }
            self.release_agent_voice(None);
            self.agent_state = None;
            true
        } else {
            false
        };

        if had_mouse {
            self.close_cursor_beacon();
            self.input_engine.on_leave_mouse_mode();
        }
        if had_kb || had_agent {
            self.input_engine.on_leave_keyboard_mode();
        }
        #[cfg(target_os = "macos")]
        self.prune_orphaned_mac_direct_touches();

        self.active_layout_key = None;
        self.modes.set_mode(ModeId::Ball);
        if self.persist.panels_open != Some(false) {
            self.persist.panels_open = Some(false);
            self.persist.save();
        }
        self.mark_all_open_panels_dirty();
    }

    /// 应用指定布局（同时展开/复用目标面板集合，读取或初始化该布局专属的坐标与缩放，并写入 state.toml）
    pub fn apply_layout(
        &mut self,
        layout_key: &str,
        requested_panels: &[ModeId],
        qh: &QueueHandle<Self>,
    ) {
        self.apply_layout_inner(layout_key, requested_panels, false, false, qh);
    }

    /// 开关或切换输入台时，复用仍在屏幕上的触控板。显式选择布局、重排仍走 apply_layout。
    fn apply_panel_change(&mut self, panels: &[ModeId], qh: &QueueHandle<Self>) {
        self.apply_layout_inner("", panels, true, false, qh);
    }

    /// 密码框 / SecureEventInput 临时自动切换（不覆盖用户持久化的 `last_layout` / `last_panels` / `last_input_deck_mode`）
    fn apply_ephemeral_secure_panel_switch(&mut self, panels: &[ModeId], qh: &QueueHandle<Self>) {
        self.apply_layout_inner("", panels, true, true, qh);
    }

    fn apply_layout_inner(
        &mut self,
        layout_key: &str,
        requested_panels: &[ModeId],
        keep_trackpad: bool,
        ephemeral_secure_switch: bool,
        qh: &QueueHandle<Self>,
    ) {
        if !ephemeral_secure_switch {
            self.secure_auto_switched_from_nine_grid = false;
        }
        let target_panels: Vec<ModeId> = canonical_panels(requested_panels)
            .into_iter()
            .filter(|m| {
                self.modes.contains(*m)
                    || (ephemeral_secure_switch && *m == ModeId::Keyboard)
            })
            .collect();

        if target_panels.is_empty() {
            self.collapse_all_panels();
            return;
        }

        let clean_key = if layout_key.trim().is_empty() {
            canonical_layout_key(&target_panels)
        } else {
            layout_key.trim().to_ascii_lowercase()
        };

        let want_mouse = target_panels.contains(&ModeId::Mouse);
        let want_kb = target_panels.contains(&ModeId::Keyboard);
        let want_t9 = target_panels.contains(&ModeId::NineGrid);
        let want_agent = target_panels.contains(&ModeId::Agent);

        // 1. 若需要打开真实 87 键键盘，先移除可能存在的临时配置辅助键盘
        if want_kb && self.is_aux_keyboard() {
            self.keyboard_state = None;
        }

        // 2. 关闭不在目标布局中的面板并触发对应的虚拟输入释放钩子
        if !want_mouse && self.trackpad_state.is_some() {
            self.release_trackpad_voice(None);
            self.trackpad_state = None;
            self.close_cursor_beacon();
            self.input_engine.on_leave_mouse_mode();
        }
        if !want_t9 && self.nine_grid_state.take().is_some() {
            if let Some(eng) = &mut self.t9_engine {
                eng.clear_composition();
            }
        }
        if !want_agent && self.agent_state.is_some() {
            if self
                .agent_state
                .as_ref()
                .and_then(|ag| ag.config_ui.as_ref())
                .is_some()
            {
                self.finish_agent_config_text_edit();
            }
            self.release_agent_voice(None);
            self.agent_state = None;
            if !want_kb {
                self.input_engine.on_leave_keyboard_mode();
            }
        }
        if !want_kb && self.is_panel_open(ModeId::Keyboard) {
            self.keyboard_state = None;
            self.input_engine.on_leave_keyboard_mode();
        }
        #[cfg(target_os = "macos")]
        self.prune_orphaned_mac_direct_touches();

        // 3. 解析该布局的专属面板位置与缩放（已有记忆则恢复，首次使用则自动平铺无重叠排布）
        let saved_geom = self.persist.layouts.get(&clean_key).cloned();
        let default_geom = self.compute_default_layout_geometry(&target_panels);
        let mut resolved_geom = saved_geom.unwrap_or_default();

        // 多个输入台同时展开时仍按整套布局平铺。不要给保留的触控板发送任何移窗请求，
        // 包括 macOS 正在临时避让外部屏幕键盘、显示位置不同于保存位置的情况。
        let pinned = self
            .trackpad_state
            .as_ref()
            .filter(|_| keep_trackpad && target_panels.len() <= 2);
        let pad_rect = pinned.map(|tp| {
            let w = &tp.window;
            (w.pos.active_x, w.pos.active_y, w.logical_w, w.logical_h)
        });
        let preserve_saved = pinned.is_some() && resolved_geom.trackpad.is_some();
        if let Some(tp) = pinned {
            resolved_geom.trackpad.get_or_insert_with(|| tp.placement());
        }
        for &panel in &target_panels {
            if panel == ModeId::Mouse && pad_rect.is_some() {
                continue;
            }
            let mut placement = resolved_geom
                .get(panel)
                .or_else(|| default_geom.get(panel))
                .unwrap_or(PanelPlacement {
                    x: 40,
                    y: 40,
                    scale: self.configured_base_scale(panel),
                });
            if let Some(rect) = pad_rect {
                placement = self.place_deck_around_trackpad(panel, placement, rect);
            }
            let applied = match panel {
                ModeId::Mouse => self.ensure_trackpad_window(placement, qh),
                ModeId::Keyboard => self.ensure_keyboard_window(placement, qh),
                ModeId::NineGrid => self.ensure_nine_grid_window(placement, qh),
                ModeId::Agent => self.ensure_agent_window(placement, qh),
                ModeId::Ball => placement,
            };
            // 临时避让不覆盖用户为显式布局保存的位置与缩放。
            if !preserve_saved || resolved_geom.get(panel).is_none() {
                resolved_geom.set(panel, applied);
            }
        }

        self.active_layout_key = Some(clean_key.clone());
        if ephemeral_secure_switch {
            self.mark_all_open_panels_dirty();
            return;
        }
        if want_agent {
            self.last_input_deck_mode = ModeId::Agent;
        } else if want_t9 {
            self.last_input_deck_mode = ModeId::NineGrid;
        } else if want_kb {
            self.last_input_deck_mode = ModeId::Keyboard;
        }
        if target_panels.len() == 1 {
            self.modes.set_mode(target_panels[0]);
            self.persist.last_mode = Some(target_panels[0]);
        } else if let Some(&first) = target_panels.first() {
            self.modes.set_mode(first);
        }

        self.persist.panels_open = Some(true);
        self.persist.last_layout = Some(clean_key.clone());
        self.persist.last_panels = target_panels.clone();
        self.persist.layouts.insert(clean_key, resolved_geom.clone());

        if target_panels.as_slice() == [ModeId::Mouse] {
            if let Some(p) = resolved_geom.get(ModeId::Mouse) {
                self.persist.trackpad_x = Some(p.x);
                self.persist.trackpad_y = Some(p.y);
                self.persist.trackpad_scale = Some(p.scale);
            }
        } else if target_panels.as_slice() == [ModeId::Keyboard] {
            if let Some(p) = resolved_geom.get(ModeId::Keyboard) {
                self.persist.keyboard_x = Some(p.x);
                self.persist.keyboard_y = Some(p.y);
                self.persist.keyboard_scale = Some(p.scale);
            }
        } else if target_panels.as_slice() == [ModeId::NineGrid] {
            if let Some(p) = resolved_geom.get(ModeId::NineGrid) {
                self.persist.nine_grid_x = Some(p.x);
                self.persist.nine_grid_y = Some(p.y);
                self.persist.nine_grid_scale = Some(p.scale);
            }
        } else if target_panels.as_slice() == [ModeId::Agent] {
            if let Some(p) = resolved_geom.get(ModeId::Agent) {
                self.persist.agent_x = Some(p.x);
                self.persist.agent_y = Some(p.y);
                self.persist.agent_scale = Some(p.scale);
            }
        }
        self.persist.save();
        self.mark_all_open_panels_dirty();
        self.reevaluate_cached_context(qh);
    }

    /// 三合一输入台分段胶囊：原地切换 `Agent / 九宫格 / 全键盘`（保持同屏的虚拟触控板不变，并继承当前输入台位置）
    pub fn switch_input_deck_mode(&mut self, target: ModeId, qh: &QueueHandle<Self>) {
        if !matches!(target, ModeId::Agent | ModeId::NineGrid | ModeId::Keyboard)
            || !self.modes.contains(target)
        {
            return;
        }
        self.last_input_deck_mode = target;
        if self.is_panel_open(target)
            && !self
                .open_panels()
                .iter()
                .any(|&m| m != ModeId::Mouse && m != target)
        {
            return;
        }

        let cur_deck_origin = self
            .agent_state
            .as_ref()
            .map(|ag| (ag.window.pos.target_x, ag.window.pos.target_y))
            .or_else(|| {
                self.nine_grid_state
                    .as_ref()
                    .map(|ng| (ng.window.pos.target_x, ng.window.pos.target_y))
            })
            .or_else(|| {
                self.keyboard_state.as_ref().and_then(|kb| {
                    if kb.aux_config_input {
                        None
                    } else {
                        Some((kb.window.pos.target_x, kb.window.pos.target_y))
                    }
                })
            });
        let mut next = Vec::with_capacity(2);
        if self.is_panel_open(ModeId::Mouse) {
            next.push(ModeId::Mouse);
        }
        next.push(target);

        if let Some((dx, dy)) = cur_deck_origin {
            let target_base_scale = self.configured_base_scale(target);
            let entry = self
                .persist
                .layouts
                .entry(canonical_layout_key(&next))
                .or_default();
            if entry.get(target).is_none() {
                entry.set(
                    target,
                    PanelPlacement {
                        x: dx,
                        y: dy,
                        scale: target_base_scale,
                    },
                );
            }
        }

        self.apply_panel_change(&next, qh);
    }

    /// 虚拟触控板顶栏 `[⌨]` 按钮：同屏一键展开或收起上次使用的三合一输入台
    pub fn toggle_input_deck_from_trackpad(&mut self, qh: &QueueHandle<Self>) {
        let open = self.open_panels();
        let any_deck_open = open
            .iter()
            .any(|m| matches!(m, ModeId::Agent | ModeId::NineGrid | ModeId::Keyboard));
        if any_deck_open {
            if self.is_panel_open(ModeId::Mouse) {
                self.apply_panel_change(&[ModeId::Mouse], qh);
            } else {
                self.collapse_all_panels();
            }
        } else {
            let deck = if self.modes.contains(self.last_input_deck_mode) {
                self.last_input_deck_mode
            } else if self.modes.contains(ModeId::Agent) {
                ModeId::Agent
            } else if self.modes.contains(ModeId::NineGrid) {
                ModeId::NineGrid
            } else {
                ModeId::Keyboard
            };
            self.toggle_panel_in_layout(deck, qh);
        }
    }

    /// 实时刷新全局主题调色板并通知所有可见毛玻璃浮层立即重绘
    pub fn refresh_theme_palette(&mut self) {
        self.palette = self.config.resolve_palette();
        if let Some(bw) = &mut self.ball_win {
            bw.needs_redraw = true;
        }
        if let Some(rs) = &mut self.radial_state {
            rs.window.needs_redraw = true;
        }
        if let Some(cb) = &mut self.context_bar_state {
            cb.window.needs_redraw = true;
        }
        if let Some(hb) = &mut self.home_bar_state {
            hb.window.needs_redraw = true;
        }
        if let Some(st) = &mut self.settings_state {
            st.window.needs_redraw = true;
        }
        self.mark_all_open_panels_dirty();
    }

    /// 动态调整悬浮球尺寸并同步环绕浮层坐标
    pub fn resize_ball_window(&mut self, qh: &QueueHandle<Self>) {
        let bsize = self.ball_surface_size();
        let mut new_pos: Option<(i32, i32)> = None;
        if let Some(bw) = &self.ball_win {
            new_pos = Some(self.clamp_ball_pos(bw.pos.target_x, bw.pos.target_y));
        }
        if let (Some((bx, by)), Some(bw)) = (new_pos, self.ball_win.as_mut()) {
            bw.request_resize_and_move(bsize, bsize, bx, by);
            bw.needs_redraw = true;
        }
        if let Some((bx, by)) = new_pos {
            self.reposition_context_bar_for_ball(bx, by, qh);
        }
    }

    /// 面板顶栏快捷按钮：在当前布局中同屏开关指定面板（例如在 Agent 上点 [触控] 即同屏并排展开/收起虚拟触控板）
    pub fn toggle_panel_in_layout(&mut self, panel: ModeId, qh: &QueueHandle<Self>) {
        if panel == ModeId::Ball || !self.modes.contains(panel) {
            return;
        }
        let mut next = self.open_panels();
        if let Some(pos) = next.iter().position(|&m| m == panel) {
            next.remove(pos);
        } else {
            next.push(panel);
        }
        self.apply_panel_change(&next, qh);
    }

    /// 单个面板右上角 `×`：仅关闭该面板；若还有其他并排面板则平滑切到剩余面板布局，若是最后一个面板则收起回悬浮球
    pub fn close_single_panel(&mut self, panel: ModeId, qh: &QueueHandle<Self>) {
        let mut next = self.open_panels();
        next.retain(|&m| m != panel);
        self.apply_panel_change(&next, qh);
    }

    /// 重置当前激活布局的手动拖拽记忆，重新执行零重叠自动平铺
    pub fn retile_current_layout(&mut self, qh: &QueueHandle<Self>) {
        let open = self.open_panels();
        if open.is_empty() {
            return;
        }
        let key = self
            .active_layout_key
            .clone()
            .unwrap_or_else(|| canonical_layout_key(&open));
        self.persist.layouts.remove(&key);
        self.apply_layout(&key, &open, qh);
    }

    fn ensure_agent_open_for_config(&mut self, qh: &QueueHandle<Self>) {
        if self.is_panel_open(ModeId::Agent) {
            return;
        }
        if !self.modes.contains(ModeId::Agent) {
            return;
        }
        let mut next = self.open_panels();
        next.push(ModeId::Agent);
        let next = canonical_panels(&next);
        let key = canonical_layout_key(&next);
        self.apply_layout(&key, &next, qh);
    }

    /// 解析 state.toml 中记忆的上次布局（支持多面板组合与自定义命名布局）
    pub fn resolve_saved_last_layout(&self) -> Option<(String, Vec<ModeId>)> {
        if let Some(last_key_raw) = &self.persist.last_layout {
            let last_key = last_key_raw.trim().to_ascii_lowercase();
            if !last_key.is_empty() && last_key != "ball" {
                // 1. 先在二级布局菜单与主轮盘动作中查找同名自定义布局（例如 layout:my_setup=agent+87）
                for item in self
                    .build_layout_picker_items()
                    .iter()
                    .chain(self.config.radial.items.iter())
                {
                    if let Some(LayoutAction::Apply { key, panels }) =
                        parse_layout_action(&item.action)
                    {
                        if key == last_key {
                            let enabled: Vec<ModeId> = panels
                                .into_iter()
                                .filter(|m| self.modes.contains(*m))
                                .collect();
                            if !enabled.is_empty() {
                                return Some((key, enabled));
                            }
                        }
                    }
                }
                // 2. 直接按标准组合键解析（如 "agent+keyboard"）
                if let Some(panels) = parse_panel_list_expr(&last_key) {
                    let enabled: Vec<ModeId> = panels
                        .into_iter()
                        .filter(|m| self.modes.contains(*m))
                        .collect();
                    if !enabled.is_empty() {
                        return Some((canonical_layout_key(&enabled), enabled));
                    }
                }
            }
        }

        if !self.persist.last_panels.is_empty() {
            let enabled: Vec<ModeId> = canonical_panels(&self.persist.last_panels)
                .into_iter()
                .filter(|m| self.modes.contains(*m))
                .collect();
            if !enabled.is_empty() {
                let key = self
                    .persist
                    .last_layout
                    .clone()
                    .filter(|s| !s.trim().is_empty() && s.trim() != "ball")
                    .unwrap_or_else(|| canonical_layout_key(&enabled));
                return Some((key, enabled));
            }
        }

        if let Some(last_mode) = self.persist.last_mode {
            if last_mode != ModeId::Ball && self.modes.contains(last_mode) {
                return Some((last_mode.config_key().to_string(), vec![last_mode]));
            }
        }

        None
    }

    fn cycle_next_layout(&mut self, qh: &QueueHandle<Self>) {
        let presets: Vec<(String, Vec<ModeId>)> = self
            .build_layout_picker_items()
            .into_iter()
            .filter_map(|it| match parse_layout_action(&it.action) {
                Some(LayoutAction::Apply { key, panels }) if !panels.is_empty() => {
                    Some((key, panels))
                }
                _ => None,
            })
            .collect();

        if presets.is_empty() {
            self.collapse_all_panels();
            return;
        }

        if !self.has_any_open_panel() {
            let (key, panels) = &presets[0];
            self.apply_layout(key, panels, qh);
            return;
        }

        let open = self.open_panels();
        let cur_key = self
            .active_layout_key
            .clone()
            .unwrap_or_else(|| canonical_layout_key(&open));
        let cur_idx = presets
            .iter()
            .position(|(k, _)| *k == cur_key)
            .or_else(|| presets.iter().position(|(_, p)| *p == open));

        match cur_idx {
            Some(idx) if idx + 1 < presets.len() => {
                let (key, panels) = &presets[idx + 1];
                self.apply_layout(key, panels, qh);
            }
            _ => {
                self.collapse_all_panels();
            }
        }
    }

    /// 单击悬浮球：
    /// - "last" 模式：任意面板展开时一键收起全部面板回悬浮球；悬浮球态下一键恢复上次整套多面板平铺布局
    /// 展开或收起上次记忆的面板布局（供「开关面板」单击模式、双击悬浮球、顶栏菜单与快捷环扇区复用）
    fn toggle_last_panel_layout(&mut self, qh: &QueueHandle<Self>) {
        if self.has_any_open_panel() {
            self.collapse_all_panels();
            return;
        }
        let resolved = self.resolve_saved_last_layout().or_else(|| {
            self.modes
                .first_panel()
                .map(|first| (first.config_key().to_string(), vec![first]))
        });
        if let Some((key, panels)) = resolved {
            if self.is_external_secure_input() && panels.contains(&ModeId::NineGrid) {
                let mut secure_panels = panels;
                secure_panels.retain(|&m| m != ModeId::NineGrid);
                if !secure_panels.contains(&ModeId::Keyboard) {
                    secure_panels.push(ModeId::Keyboard);
                }
                let secure_panels = canonical_panels(&secure_panels);
                self.apply_ephemeral_secure_panel_switch(&secure_panels, qh);
                self.secure_auto_switched_from_nine_grid = true;
                self.reevaluate_cached_context(qh);
            } else {
                self.apply_layout(&key, &panels, qh);
            }
        }
    }

    /// 单击悬浮球主动作：
    /// - "ring"（默认）：仿 iOS 小白点展开智能快捷圆环（若已有被手动收拢的内容环则优先恢复展开），点完即收；双击秒开/秒关上次面板
    /// - "last"        ：直接展开/收起上次使用的面板布局
    /// - "cycle"       ：在预设布局列表与悬浮球收起态之间顺序循环
    fn handle_ball_tap(&mut self, qh: &QueueHandle<Self>) {
        if self.config.ball_tap_mode.eq_ignore_ascii_case("cycle") {
            self.quick_ring_open = false;
            self.cycle_next_layout(qh);
            return;
        }
        if self.config.ball_tap_mode.eq_ignore_ascii_case("last") {
            self.quick_ring_open = false;
            self.toggle_last_panel_layout(qh);
            return;
        }

        self.last_ball_tap_at = Some(Instant::now());
        if self.config.smart_context.enabled && self.context_engine.manual_collapsed {
            self.context_engine.manual_collapsed = false;
            self.quick_ring_open = self.config.smart_context.normalized_trigger_mode() != "auto";
            self.reevaluate_cached_context(qh);
        } else {
            self.quick_ring_anchor = None;
            self.quick_ring_open = !self.quick_ring_open;
            self.sync_context_ui(qh);
        }
    }

    fn ensure_keyboard_window(
        &mut self,
        placement: PanelPlacement,
        qh: &QueueHandle<Self>,
    ) -> PanelPlacement {
        let sc_count = self.config.keyboard.shortcuts.len();
        let show_mouse_switch = self.modes.contains(ModeId::Mouse);
        let show_agent_switch = self.modes.contains(ModeId::Agent);
        let init_scale = KeyboardLayout::clamp_scale_for_screen(
            placement.scale,
            self.screen_w,
            self.screen_h,
            sc_count,
            show_mouse_switch,
        );
        let layout = KeyboardLayout::compute(init_scale, sc_count, show_mouse_switch)
            .with_agent_switch(show_agent_switch)
            .with_nine_grid_switch(
                self.modes.contains(ModeId::NineGrid),
                self.nine_grid_state.is_some(),
            )
            .with_settings(true);
        let (kx, ky) = self.clamp_keyboard_pos(placement.x, placement.y, layout.width, layout.height);

        if self.is_aux_keyboard() {
            self.keyboard_state = None;
        }

        if let Some(kb) = &mut self.keyboard_state {
            let nw = layout.width;
            let nh = layout.height;
            kb.layout = layout;
            kb.window.request_resize_and_move(nw, nh, kx, ky);
            kb.window.needs_redraw = true;
            return PanelPlacement {
                x: kx,
                y: ky,
                scale: init_scale,
            };
        }

        if let Some(win) = self.create_overlay_window(
            SurfaceRole::Keyboard,
            "gesturegear-keyboard",
            qh,
            kx,
            ky,
            layout.width,
            layout.height,
        ) {
            self.keyboard_state = Some(KeyboardState {
                window: win,
                layout,
                modifiers: ModifierBank::with_system_settings(),
                touches: HashMap::new(),
                header_grab: None,
                resize_grab: None,
                repeat_state: None,
                shortcut_flash: None,
                aux_config_input: false,
                last_resize_tap_at: None,
            });
        }

        PanelPlacement {
            x: kx,
            y: ky,
            scale: init_scale,
        }
    }

    fn apply_keyboard_scale(&mut self, desired_scale: f32, persist_immediately: bool) {
        let sc_count = self.config.keyboard.shortcuts.len();
        let show_mouse_switch = self.modes.contains(ModeId::Mouse);
        let show_agent_switch = self.modes.contains(ModeId::Agent);
        let clamped_scale = KeyboardLayout::clamp_scale_for_screen(
            desired_scale,
            self.screen_w,
            self.screen_h,
            sc_count,
            show_mouse_switch,
        );

        let Some(kb_ref) = &self.keyboard_state else {
            return;
        };
        if (kb_ref.layout.scale - clamped_scale).abs() < 0.004 {
            if persist_immediately {
                self.save_current_layout_geometry();
            }
            return;
        }

        let new_layout = KeyboardLayout::compute(clamped_scale, sc_count, show_mouse_switch)
            .with_agent_switch(show_agent_switch)
            .with_nine_grid_switch(
                self.modes.contains(ModeId::NineGrid),
                self.nine_grid_state.is_some(),
            )
            .with_settings(true);
        let cur_x = kb_ref.window.pos.target_x;
        let cur_y = kb_ref.window.pos.target_y;
        let (nx, ny) = self.clamp_keyboard_pos(cur_x, cur_y, new_layout.width, new_layout.height);

        if let Some(kb) = &mut self.keyboard_state {
            let nw = new_layout.width;
            let nh = new_layout.height;
            kb.layout = new_layout;
            kb.window.request_resize_and_move(nw, nh, nx, ny);
            kb.window.needs_redraw = true;
        }

        if persist_immediately {
            self.save_current_layout_geometry();
        }
    }

    // ====================== 手机式九宫格输入法（T9）窗口与微手势系统 ======================

    fn ensure_t9_engine(&mut self) -> &mut T9Engine {
        let suppress = self.is_external_secure_input();
        let init_sub = self.config.nine_grid.default_sub_mode.trim().to_ascii_lowercase();
        let eng = self.t9_engine.get_or_insert_with(|| {
            // 预热解压内置词库（首次打开 ~8ms，平时纯悬浮球态 0 额外内存）
            let _ = crate::t9_dict::global_t9_dict();
            let mut eng = T9Engine::new();
            match init_sub.as_str() {
                "en" | "english" => {
                    eng.sub_mode = T9SubMode::EnT9;
                    eng.primary_lang = T9SubMode::EnT9;
                }
                "123" | "num" | "number" => {
                    eng.sub_mode = T9SubMode::Num123;
                }
                _ => {}
            }
            eng
        });
        eng.suppress_user_dict_learning = suppress;
        eng
    }

    fn compute_nine_grid_layout_for(&mut self, scale: f32) -> NineGridLayout {
        let show_kb = self.modes.contains(ModeId::Keyboard);
        let show_ag = self.modes.contains(ModeId::Agent);
        let show_ms = self.modes.contains(ModeId::Mouse);
        let clamped = NineGridLayout::clamp_scale_for_screen(scale, self.screen_w, self.screen_h);
        let eng = self.ensure_t9_engine();
        NineGridLayout::compute(clamped, eng, show_kb, show_ag, show_ms, true)
    }

    fn refresh_nine_grid_layout(&mut self) {
        let Some(cur_scale) = self.nine_grid_state.as_ref().map(|ng| ng.layout.scale) else {
            return;
        };
        let new_layout = self.compute_nine_grid_layout_for(cur_scale);
        if let Some(ng) = &mut self.nine_grid_state {
            ng.layout = new_layout;
            ng.window.needs_redraw = true;
        }
    }

    fn ensure_nine_grid_window(
        &mut self,
        placement: PanelPlacement,
        qh: &QueueHandle<Self>,
    ) -> PanelPlacement {
        let layout = self.compute_nine_grid_layout_for(placement.scale);
        let init_scale = layout.scale;
        let (nx, ny) =
            self.clamp_keyboard_pos(placement.x, placement.y, layout.width, layout.height);

        if let Some(ng) = &mut self.nine_grid_state {
            let nw = layout.width;
            let nh = layout.height;
            ng.layout = layout;
            ng.window.request_resize_and_move(nw, nh, nx, ny);
            ng.window.needs_redraw = true;
            return PanelPlacement {
                x: nx,
                y: ny,
                scale: init_scale,
            };
        }

        if let Some(win) = self.create_overlay_window(
            SurfaceRole::NineGrid,
            "gesturegear-nine-grid",
            qh,
            nx,
            ny,
            layout.width,
            layout.height,
        ) {
            self.nine_grid_state = Some(NineGridState {
                window: win,
                layout,
                gesture: NineGridGestureState::default(),
                touches: HashMap::new(),
                header_grab: None,
                resize_grab: None,
                scroll_acc: 0.0,
                last_typing_input_at: None,
                last_resize_tap_at: None,
            });
        }

        PanelPlacement {
            x: nx,
            y: ny,
            scale: init_scale,
        }
    }

    fn apply_nine_grid_scale(&mut self, desired_scale: f32, persist_immediately: bool) {
        let clamped_scale =
            NineGridLayout::clamp_scale_for_screen(desired_scale, self.screen_w, self.screen_h);
        let Some((old_scale, cur_x, cur_y)) = self
            .nine_grid_state
            .as_ref()
            .map(|ng| (ng.layout.scale, ng.window.pos.target_x, ng.window.pos.target_y))
        else {
            return;
        };
        if (old_scale - clamped_scale).abs() < 0.004 {
            if persist_immediately {
                self.save_current_layout_geometry();
            }
            return;
        }

        let new_layout = self.compute_nine_grid_layout_for(clamped_scale);
        let (nx, ny) =
            self.clamp_keyboard_pos(cur_x, cur_y, new_layout.width, new_layout.height);
        if let Some(ng) = &mut self.nine_grid_state {
            let nw = new_layout.width;
            let nh = new_layout.height;
            ng.layout = new_layout;
            ng.window.request_resize_and_move(nw, nh, nx, ny);
            ng.window.needs_redraw = true;
        }
        if persist_immediately {
            self.save_current_layout_geometry();
        }
    }

    fn dispatch_t9_output(&mut self, out: T9Output, conn: &Connection, qh: &QueueHandle<Self>) {
        match out {
            T9Output::None => {}
            T9Output::CommitText(text) => {
                if text.is_empty() {
                    return;
                }
                if self.is_settings_editing() {
                    self.apply_settings_text_op(TextOp::Push(text), qh);
                } else if self.is_agent_config_editing() {
                    let mut changed = false;
                    if let Some(ag) = &mut self.agent_state {
                        if let Some(cu) = &mut ag.config_ui {
                            changed = cu.on_text_op(TextOp::Push(text), &mut self.config.agent);
                            if changed {
                                cu.saved_flash_until = Some(Instant::now() + SAVED_FLASH);
                            }
                            ag.window.needs_redraw = true;
                        }
                    }
                    if changed {
                        self.save_config_file();
                    }
                } else {
                    let secure = self.is_external_secure_input();
                    commit_t9_text_with_policy(&text, &mut self.input_engine, conn, secure);
                }
            }
            T9Output::ForwardKey(keycode) => {
                if self.is_settings_editing() {
                    let op = match keycode {
                        KEY_BACKSPACE => Some(TextOp::Backspace),
                        KEY_ENTER => Some(TextOp::Finish),
                        _ => None,
                    };
                    if let Some(o) = op {
                        self.apply_settings_text_op(o, qh);
                    }
                } else if self.is_agent_config_editing() {
                    let op = match keycode {
                        KEY_BACKSPACE => Some(TextOp::Backspace),
                        KEY_ENTER => Some(TextOp::Finish),
                        _ => None,
                    };
                    if let Some(o) = op {
                        let is_finish = matches!(o, TextOp::Finish);
                        let mut changed = false;
                        if let Some(ag) = &mut self.agent_state {
                            if let Some(cu) = &mut ag.config_ui {
                                changed = cu.on_text_op(o, &mut self.config.agent);
                                if changed {
                                    cu.saved_flash_until = Some(Instant::now() + SAVED_FLASH);
                                }
                                ag.window.needs_redraw = true;
                            }
                        }
                        if changed {
                            self.save_config_file();
                        }
                        if is_finish {
                            self.close_config_text_keyboard();
                        }
                    }
                } else {
                    self.input_engine.send_key_chord(conn, 0, keycode);
                }
            }
        }
    }

    fn tick_nine_grid_timers(&mut self, now: Instant, conn: &Connection, qh: &QueueHandle<Self>) {
        if self.nine_grid_state.is_none() {
            return;
        }

        // 1. 英文 [拼字母] 连按超时自动上屏
        let mut timeout_out = T9Output::None;
        if let Some(eng) = &mut self.t9_engine {
            timeout_out = eng.poll_timeout(now);
        }
        if timeout_out != T9Output::None {
            self.dispatch_t9_output(timeout_out, conn, qh);
            self.refresh_nine_grid_layout();
        }

        // 2. 退格长按连续删除（组字缓冲内逐码回退，缓冲为空后连续向焦点窗口发 Backspace）
        let rep_interval =
            Duration::from_millis(self.config.nine_grid.repeat_interval_ms.max(24));
        let mut fire_bksp = false;
        if let Some(ng) = &mut self.nine_grid_state {
            if let Some(next_at) = ng.gesture.repeat_backspace_next {
                if now >= next_at {
                    fire_bksp = true;
                    ng.gesture.repeat_backspace_next = Some(now + rep_interval);
                }
            }
        }
        if fire_bksp {
            let out = self.ensure_t9_engine().on_backspace();
            self.dispatch_t9_output(out, conn, qh);
            self.refresh_nine_grid_layout();
        }

        // 3. 按住 `1..=9` 键帽满 195ms 自动弹出单字母/标点滑选气泡
        let sub_mode = self
            .t9_engine
            .as_ref()
            .map(|e| e.sub_mode)
            .unwrap_or(T9SubMode::ZhT9);
        if matches!(sub_mode, T9SubMode::ZhT9 | T9SubMode::EnT9) {
            if let Some(ng) = &mut self.nine_grid_state {
                if ng.gesture.bubble.is_none() && ng.gesture.flick_preview.is_none() {
                    if let (Some(NineGridHit::DigitKey(d)), Some(press_at)) =
                        (ng.gesture.pressed_hit, ng.gesture.press_at)
                    {
                        let moved = ((ng.gesture.last_pos.0 - ng.gesture.press_origin.0).powi(2)
                            + (ng.gesture.last_pos.1 - ng.gesture.press_origin.1).powi(2))
                        .sqrt();
                        let max_moved = ng
                            .touches
                            .values()
                            .map(|t| t.stroke.max_move)
                            .fold(moved, f64::max);
                        if (1..=9).contains(&d)
                            && max_moved < 13.0 * (ng.layout.scale as f64)
                            && now.saturating_duration_since(press_at)
                                >= Duration::from_millis(LONG_PRESS_POPUP_MS)
                        {
                            if let Some(cell) =
                                ng.layout.grid_cells.iter().find(|c| c.digit == d)
                            {
                                let opts = long_press_options_for(d, sub_mode);
                                if !opts.is_empty() {
                                    let mut bubble = LongPressBubble {
                                        digit: d,
                                        anchor_rect: cell.rect,
                                        options: opts,
                                        selected_idx: 0,
                                    };
                                    bubble.update_selection(
                                        ng.gesture.last_pos.0,
                                        ng.layout.width,
                                        ng.layout.scale,
                                    );
                                    ng.gesture.bubble = Some(bubble);
                                    ng.window.needs_redraw = true;
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    fn on_nine_grid_touch_down(
        &mut self,
        id: i32,
        lx: f64,
        ly: f64,
        conn: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        self.touch_activity();
        self.note_cursor_locator_disrupted();
        let now = Instant::now();
        let rep_delay = Duration::from_millis(self.config.nine_grid.repeat_delay_ms.max(180));
        let mut bksp_fire_now = false;

        // 多指交替快打叠按（Rollover）：若上一指按在数字键/空格上尚未抬起且未进入气泡/上滑/滑光标态，
        // 在第二指按下瞬间先把上一指按时序立即落键，既避免字母顺序倒置，也杜绝上一指收尾漂移误触发数字上滑。
        let mut rollover_hits: Vec<(Instant, NineGridHit)> = Vec::new();
        if let Some(ng) = &mut self.nine_grid_state {
            let incoming_hit = ng.layout.hit_test(lx, ly);
            let is_typing_target = !matches!(
                incoming_hit,
                NineGridHit::HeaderDrag | NineGridHit::ResizeHandle | NineGridHit::Background
            );
            if is_typing_target
                && ng.gesture.bubble.is_none()
                && ng.gesture.flick_preview.is_none()
                && !ng.gesture.space_cursor_sliding
                && !ng.gesture.cand_drag_scrolling
            {
                let stale_ids: Vec<i32> = ng
                    .touches
                    .iter()
                    .filter_map(|(&old_id, pt)| {
                        if old_id != id
                            && matches!(
                                pt.hit,
                                NineGridHit::DigitKey(0..=9) | NineGridHit::SpaceBtn
                            )
                        {
                            Some(old_id)
                        } else {
                            None
                        }
                    })
                    .collect();
                for old_id in stale_ids {
                    if let Some(old_pt) = ng.touches.remove(&old_id) {
                        rollover_hits.push((old_pt.stroke.down_at, old_pt.hit));
                    }
                }
            }
        }
        if !rollover_hits.is_empty() {
            rollover_hits.sort_by_key(|&(t, _)| t);
            for (_, r_hit) in rollover_hits {
                let out = match r_hit {
                    NineGridHit::DigitKey(0) => T9Output::CommitText("0".into()),
                    NineGridHit::DigitKey(d) => self.ensure_t9_engine().on_digit_key(d, now),
                    NineGridHit::SpaceBtn => self.ensure_t9_engine().on_space(),
                    _ => T9Output::None,
                };
                if out != T9Output::None {
                    self.dispatch_t9_output(out, conn, qh);
                }
            }
            if let Some(ng) = &mut self.nine_grid_state {
                ng.last_typing_input_at = Some(now);
            }
            self.refresh_nine_grid_layout();
        }

        let composing_at_down = self
            .t9_engine
            .as_ref()
            .map(|e| e.is_composing())
            .unwrap_or(false);

        if let Some(ng) = &mut self.nine_grid_state {
            let mut hit = ng.layout.hit_test(lx, ly);
            if (hit == NineGridHit::HeaderDrag && ng.header_grab.is_some())
                || (hit == NineGridHit::ResizeHandle && ng.resize_grab.is_some())
            {
                hit = NineGridHit::Background;
            }
            let key_rect = ng.layout.key_rect_for_hit(hit);
            let ms_since_prev_input = ng
                .last_typing_input_at
                .map(|t| now.saturating_duration_since(t).as_millis() as u64);
            let gx = ng.window.pos.active_x as f64 + lx;
            let gy = ng.window.pos.active_y as f64 + ly;

            match hit {
                NineGridHit::HeaderDrag => {
                    ng.header_grab = Some((ng.window.pos.active_x, ng.window.pos.active_y, lx, ly));
                }
                NineGridHit::ResizeHandle => {
                    ng.resize_grab = Some(ResizeGrab {
                        orig_win_x: ng.window.pos.active_x,
                        orig_win_y: ng.window.pos.active_y,
                        start_lx: lx,
                        start_ly: ly,
                        start_w: ng.layout.width,
                        start_h: ng.layout.height,
                    });
                }
                NineGridHit::BackspaceBtn => {
                    bksp_fire_now = true;
                    ng.last_typing_input_at = Some(now);
                    ng.gesture.repeat_backspace_next = Some(now + rep_delay);
                }
                _ => {}
            }

            ng.gesture.pressed_hit = Some(hit);
            ng.gesture.press_origin = (lx, ly);
            ng.gesture.last_pos = (lx, ly);
            ng.gesture.press_at = Some(now);
            ng.gesture.bubble = None;
            ng.gesture.flick_preview = None;
            ng.gesture.space_cursor_sliding = false;
            ng.gesture.space_accum_dx = 0.0;
            ng.gesture.cand_drag_scrolling = false;
            ng.gesture.cand_drag_accum_dx = 0.0;

            ng.touches.insert(
                id,
                NineGridTouchPoint {
                    hit,
                    stroke: NineGridStroke::new(
                        lx,
                        ly,
                        now,
                        composing_at_down,
                        ms_since_prev_input,
                        key_rect,
                    ),
                    start_global_x: gx,
                    start_global_y: gy,
                },
            );
            ng.window.needs_redraw = true;
        }

        if bksp_fire_now {
            let out = self.ensure_t9_engine().on_backspace();
            self.dispatch_t9_output(out, conn, qh);
            self.refresh_nine_grid_layout();
        }
    }

    fn on_nine_grid_touch_motion(
        &mut self,
        id: i32,
        lx: f64,
        ly: f64,
        conn: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        let now = Instant::now();
        let flick_enabled = self.config.nine_grid.flick_up_number
            && matches!(
                self.t9_engine
                    .as_ref()
                    .map(|e| e.sub_mode)
                    .unwrap_or(T9SubMode::ZhT9),
                T9SubMode::ZhT9 | T9SubMode::EnT9
            );
        let mut new_move_pos: Option<(i32, i32, u32, u32)> = None;
        let mut target_resize_w: Option<f64> = None;
        let mut cursor_arrows: Vec<u32> = Vec::new();
        let mut cand_scroll_delta: i32 = 0;

        if let Some(ng) = &mut self.nine_grid_state {
            let active_x = ng.window.pos.active_x;
            let active_y = ng.window.pos.active_y;
            let lw = ng.layout.width;
            let lh = ng.layout.height;
            let scale_f32 = ng.layout.scale;
            let sc = scale_f32 as f64;
            let header_grab = ng.header_grab;
            let resize_grab = ng.resize_grab;

            let Some(pt) = ng.touches.get_mut(&id) else {
                return;
            };
            let step_dx = lx - pt.stroke.last_lx;
            pt.stroke.record_motion(lx, ly);
            ng.gesture.last_pos = (lx, ly);

            match pt.hit {
                NineGridHit::HeaderDrag => {
                    if let Some((ox_w, oy_w, _, _)) = header_grab {
                        let latch = Self::touch_latches_surface_origin(id >= 0);
                        let bx = if latch { ox_w } else { active_x };
                        let by = if latch { oy_w } else { active_y };
                        let gx = bx as f64 + lx;
                        let gy = by as f64 + ly;
                        let gdist =
                            ((gx - pt.start_global_x).powi(2) + (gy - pt.start_global_y).powi(2))
                                .sqrt();
                        if gdist > pt.stroke.max_move {
                            pt.stroke.max_move = gdist;
                        }
                    }
                }
                NineGridHit::ResizeHandle => {
                    if let Some(grab) = resize_grab {
                        let latch = Self::touch_latches_surface_origin(id >= 0);
                        let bx = if latch { grab.orig_win_x } else { active_x };
                        let by = if latch { grab.orig_win_y } else { active_y };
                        let gx = bx as f64 + lx;
                        let gy = by as f64 + ly;
                        let gdist =
                            ((gx - pt.start_global_x).powi(2) + (gy - pt.start_global_y).powi(2))
                                .sqrt();
                        if gdist > pt.stroke.max_move {
                            pt.stroke.max_move = gdist;
                        }
                    }
                }
                _ => {}
            }

            // 若长按气泡已激活，水平滑动实时切换选中字母/标点
            if let Some(ref mut bubble) = ng.gesture.bubble {
                if bubble.update_selection(lx, lw, scale_f32) {
                    ng.window.needs_redraw = true;
                }
                return;
            }

            match pt.hit {
                NineGridHit::HeaderDrag => {
                    if let Some((orig_x, orig_y, ox, oy)) = header_grab {
                        let (bx, by) = if Self::touch_latches_surface_origin(id >= 0) {
                            (orig_x, orig_y)
                        } else {
                            (active_x, active_y)
                        };
                        let nx = (bx as f64 + (lx - ox)).round() as i32;
                        let ny = (by as f64 + (ly - oy)).round() as i32;
                        new_move_pos = Some((nx, ny, lw, lh));
                    }
                }
                NineGridHit::ResizeHandle => {
                    if let Some(grab) = resize_grab {
                        let bx = if Self::touch_latches_surface_origin(id >= 0) {
                            grab.orig_win_x
                        } else {
                            active_x
                        };
                        let cur_gx = bx as f64 + lx;
                        let start_gx = grab.orig_win_x as f64 + grab.start_lx;
                        target_resize_w =
                            Some((grab.start_w as f64 + (cur_gx - start_gx)).max(190.0));
                    }
                }
                NineGridHit::DigitKey(d) if (1..=9).contains(&d) => {
                    if ng.gesture.pressed_hit == Some(NineGridHit::DigitKey(d)) {
                        let want_preview = if flick_enabled
                            && pt.stroke.is_valid_number_flick(now, scale_f32, false)
                        {
                            Some(d)
                        } else {
                            None
                        };
                        if ng.gesture.flick_preview != want_preview {
                            ng.gesture.flick_preview = want_preview;
                            ng.window.needs_redraw = true;
                        }
                    }
                }
                NineGridHit::SpaceBtn => {
                    let dx_total = lx - pt.stroke.start_lx;
                    let dy_total = ly - pt.stroke.start_ly;
                    if !ng.gesture.space_cursor_sliding
                        && ng.gesture.flick_preview.is_none()
                        && dx_total.abs() >= 11.5 * sc
                        && dx_total.abs() > dy_total.abs() * 1.15
                    {
                        ng.gesture.space_cursor_sliding = true;
                        ng.gesture.space_accum_dx = dx_total;
                        ng.window.needs_redraw = true;
                    } else if ng.gesture.space_cursor_sliding {
                        ng.gesture.space_accum_dx += step_dx;
                    }
                    if ng.gesture.space_cursor_sliding {
                        if ng.gesture.flick_preview.take().is_some() {
                            ng.window.needs_redraw = true;
                        }
                        let step_unit = (13.5 * sc).max(8.0);
                        while ng.gesture.space_accum_dx >= step_unit {
                            ng.gesture.space_accum_dx -= step_unit;
                            cursor_arrows.push(KEY_RIGHT);
                        }
                        while ng.gesture.space_accum_dx <= -step_unit {
                            ng.gesture.space_accum_dx += step_unit;
                            cursor_arrows.push(KEY_LEFT);
                        }
                    } else if ng.gesture.pressed_hit == Some(NineGridHit::SpaceBtn) {
                        let want_preview = if flick_enabled
                            && pt.stroke.is_valid_number_flick(now, scale_f32, true)
                        {
                            Some(0)
                        } else {
                            None
                        };
                        if ng.gesture.flick_preview != want_preview {
                            ng.gesture.flick_preview = want_preview;
                            ng.window.needs_redraw = true;
                        }
                    }
                }
                NineGridHit::Candidate(_) | NineGridHit::CandidateBarArea => {
                    let dx_total = lx - pt.stroke.start_lx;
                    if !ng.gesture.cand_drag_scrolling && dx_total.abs() >= 10.0 * sc {
                        ng.gesture.cand_drag_scrolling = true;
                        ng.gesture.cand_drag_accum_dx = dx_total;
                    } else if ng.gesture.cand_drag_scrolling {
                        ng.gesture.cand_drag_accum_dx += step_dx;
                    }
                    if ng.gesture.cand_drag_scrolling {
                        let pill_step = (28.0 * sc).max(16.0);
                        while ng.gesture.cand_drag_accum_dx <= -pill_step {
                            ng.gesture.cand_drag_accum_dx += pill_step;
                            cand_scroll_delta += 1;
                        }
                        while ng.gesture.cand_drag_accum_dx >= pill_step {
                            ng.gesture.cand_drag_accum_dx -= pill_step;
                            cand_scroll_delta -= 1;
                        }
                    }
                }
                _ => {}
            }
        }

        if let Some((nx, ny, lw, lh)) = new_move_pos {
            let (cx, cy) = self.clamp_keyboard_pos(nx, ny, lw, lh);
            if let Some(ng) = &mut self.nine_grid_state {
                ng.window.request_move(cx, cy, conn, qh);
            }
        }
        if let Some(tw) = target_resize_w {
            let next_s = NineGridLayout::scale_from_target_width(tw, self.screen_w, self.screen_h);
            self.apply_nine_grid_scale(next_s, false);
        }
        for kc in cursor_arrows {
            self.input_engine.send_key_chord(conn, 0, kc);
        }
        if cand_scroll_delta != 0 {
            self.on_nine_grid_scroll_steps(cand_scroll_delta, false);
        }
    }

    fn on_nine_grid_touch_up(&mut self, id: i32, conn: &Connection, qh: &QueueHandle<Self>) {
        self.touch_activity();
        let step = self.config.nine_grid.scale_step.clamp(0.05, 0.35);
        let default_scale = self.config.nine_grid.scale;
        let flick_enabled = self.config.nine_grid.flick_up_number;

        let mut close_panel = false;
        let mut switch_deck: Option<ModeId> = None;
        let mut toggle_panel: Option<ModeId> = None;
        let mut open_settings = false;
        let mut scale_request: Option<f32> = None;
        let mut save_geom = false;
        let mut bubble_pick: Option<char> = None;
        let mut release_hit: Option<(NineGridHit, NineGridStroke, f32, bool, bool)> = None;

        if let Some(ng) = &mut self.nine_grid_state {
            let Some(pt) = ng.touches.remove(&id) else {
                return;
            };
            let sc = ng.layout.scale;
            let space_slid = ng.gesture.space_cursor_sliding;
            let cand_scrolled = ng.gesture.cand_drag_scrolling;
            if let Some(b) = ng.gesture.bubble.take() {
                bubble_pick = b.current_char();
            }
            ng.gesture.reset();
            if let Some(rem) = ng.touches.values().max_by_key(|t| t.stroke.down_at) {
                ng.gesture.pressed_hit = Some(rem.hit);
                ng.gesture.press_origin = (rem.stroke.start_lx, rem.stroke.start_ly);
                ng.gesture.last_pos = (rem.stroke.last_lx, rem.stroke.last_ly);
                ng.gesture.press_at = Some(rem.stroke.down_at);
            }
            ng.window.needs_redraw = true;

            if bubble_pick.is_none() {
                let release_now = Instant::now();
                match pt.hit {
                    NineGridHit::HeaderDrag => {
                        ng.header_grab = None;
                        save_geom = true;
                    }
                    NineGridHit::ResizeHandle => {
                        ng.resize_grab = None;
                        if pt.stroke.max_move < 10.0 {
                            if ng
                                .last_resize_tap_at
                                .map(|t| release_now.duration_since(t) <= Duration::from_millis(380))
                                .unwrap_or(false)
                            {
                                ng.last_resize_tap_at = None;
                                scale_request = Some(default_scale);
                            } else {
                                ng.last_resize_tap_at = Some(release_now);
                            }
                        } else {
                            ng.last_resize_tap_at = None;
                        }
                        save_geom = true;
                    }
                    NineGridHit::CloseBtn if pt.stroke.max_move < 20.0 => close_panel = true,
                    NineGridHit::SwitchKeyboardBtn if pt.stroke.max_move < 20.0 => {
                        switch_deck = Some(ModeId::Keyboard);
                    }
                    NineGridHit::SwitchAgentBtn if pt.stroke.max_move < 20.0 => {
                        switch_deck = Some(ModeId::Agent);
                    }
                    NineGridHit::SwitchMouseBtn if pt.stroke.max_move < 20.0 => {
                        toggle_panel = Some(ModeId::Mouse);
                    }
                    NineGridHit::SettingsBtn if pt.stroke.max_move < 20.0 => open_settings = true,
                    NineGridHit::ZoomOutBtn if pt.stroke.max_move < 20.0 => {
                        scale_request = Some(sc - step);
                    }
                    NineGridHit::ZoomInBtn if pt.stroke.max_move < 20.0 => {
                        scale_request = Some(sc + step);
                    }
                    NineGridHit::ZoomResetBtn if pt.stroke.max_move < 20.0 => {
                        scale_request = Some(default_scale);
                    }
                    other => {
                        release_hit = Some((other, pt.stroke, sc, space_slid, cand_scrolled));
                    }
                }
            }
        }

        if close_panel {
            self.close_single_panel(ModeId::NineGrid, qh);
            return;
        }
        if let Some(deck_mode) = switch_deck {
            self.switch_input_deck_mode(deck_mode, qh);
            return;
        }
        if let Some(panel) = toggle_panel {
            self.toggle_panel_in_layout(panel, qh);
            return;
        }
        if open_settings {
            self.open_settings_window(qh);
            return;
        }
        if let Some(target_s) = scale_request {
            self.apply_nine_grid_scale(target_s, true);
            return;
        }
        if save_geom {
            self.save_current_layout_geometry();
            return;
        }

        let now = Instant::now();
        let mut t9_out = T9Output::None;
        let mut need_relayout = false;
        // Some(Some(now)) 表示常规文字/候选点击（刷新连打保护计时）；Some(None) 表示蓄意上滑输数字（解除连打锁定方便连滑多个数字）
        let mut typing_cadence_update: Option<Option<Instant>> = None;

        if let Some(ch) = bubble_pick {
            t9_out = self.ensure_t9_engine().on_long_press_pick_char(ch);
            typing_cadence_update = Some(Some(now));
            need_relayout = true;
        } else if let Some((hit, stroke, sc, space_slid, cand_scrolled)) = release_hit {
            let is_tap = stroke.max_move < (24.0 * (sc as f64)).max(18.0);
            let is_key_tap = stroke.is_valid_key_tap(now, sc);

            match hit {
                NineGridHit::DigitKey(d) => {
                    let eng = self.ensure_t9_engine();
                    if d == 0 {
                        if is_key_tap {
                            t9_out = T9Output::CommitText("0".into());
                            typing_cadence_update = Some(Some(now));
                        }
                    } else if flick_enabled
                        && matches!(eng.sub_mode, T9SubMode::ZhT9 | T9SubMode::EnT9)
                        && stroke.is_valid_number_flick(now, sc, false)
                    {
                        t9_out = eng.on_flick_number(d);
                        typing_cadence_update = Some(None);
                    } else if is_key_tap {
                        t9_out = eng.on_digit_key(d, now);
                        typing_cadence_update = Some(Some(now));
                    }
                    need_relayout = true;
                }
                NineGridHit::SpaceBtn => {
                    if !space_slid {
                        let eng = self.ensure_t9_engine();
                        if flick_enabled
                            && matches!(eng.sub_mode, T9SubMode::ZhT9 | T9SubMode::EnT9)
                            && stroke.is_valid_number_flick(now, sc, true)
                        {
                            t9_out = eng.on_flick_number(0);
                            typing_cadence_update = Some(None);
                        } else if is_key_tap {
                            t9_out = eng.on_space();
                            typing_cadence_update = Some(Some(now));
                        }
                        need_relayout = true;
                    }
                }
                NineGridHit::Candidate(c_idx) if !cand_scrolled && (is_tap || is_key_tap) => {
                    t9_out = self.ensure_t9_engine().commit_candidate(c_idx);
                    typing_cadence_update = Some(Some(now));
                    need_relayout = true;
                }
                NineGridHit::ExpandCandidatesBtn if is_tap => {
                    let eng = self.ensure_t9_engine();
                    if !eng.candidates.is_empty() {
                        eng.expanded_candidates = !eng.expanded_candidates;
                        eng.candidate_scroll_offset = 0;
                        need_relayout = true;
                    }
                }
                NineGridHit::ExpandedPagePrev if is_tap => {
                    let eng = self.ensure_t9_engine();
                    eng.candidate_scroll_offset = eng.candidate_scroll_offset.saturating_sub(16);
                    need_relayout = true;
                }
                NineGridHit::ExpandedPageNext if is_tap => {
                    let eng = self.ensure_t9_engine();
                    if eng.candidate_scroll_offset + 16 < eng.candidates.len() {
                        eng.candidate_scroll_offset += 16;
                        need_relayout = true;
                    }
                }
                NineGridHit::Filter(f_idx) if is_tap || is_key_tap => {
                    self.ensure_t9_engine().select_filter(f_idx);
                    typing_cadence_update = Some(Some(now));
                    need_relayout = true;
                }
                NineGridHit::FilterPagePrev if is_tap => {
                    let eng = self.ensure_t9_engine();
                    let step_n = if eng.sub_mode == T9SubMode::EnT9 { 3 } else { 4 };
                    eng.filter_scroll_offset = eng.filter_scroll_offset.saturating_sub(step_n);
                    need_relayout = true;
                }
                NineGridHit::FilterPageNext if is_tap => {
                    let eng = self.ensure_t9_engine();
                    let step_n = if eng.sub_mode == T9SubMode::EnT9 { 3 } else { 4 };
                    if eng.filter_scroll_offset + step_n < eng.filters.len() {
                        eng.filter_scroll_offset += step_n;
                        need_relayout = true;
                    }
                }
                NineGridHit::ShiftBtn if is_tap => {
                    self.ensure_t9_engine().on_shift_tap(now);
                    typing_cadence_update = Some(Some(now));
                    need_relayout = true;
                }
                NineGridHit::EnMultitapBtn if is_tap => {
                    t9_out = self.ensure_t9_engine().toggle_en_multitap();
                    need_relayout = true;
                }
                NineGridHit::LeftPunct(p_idx) if is_tap => {
                    let eng = self.ensure_t9_engine();
                    let sym = if eng.sub_mode == T9SubMode::EnT9 {
                        EN_IDLE_LEFT_PUNCT.get(p_idx).copied().unwrap_or(".")
                    } else {
                        ZH_IDLE_LEFT_PUNCT.get(p_idx).copied().unwrap_or("，")
                    };
                    t9_out = eng.commit_direct_symbol(sym);
                    typing_cadence_update = Some(Some(now));
                    need_relayout = true;
                }
                NineGridHit::NumOp(op) if is_tap => {
                    t9_out = self
                        .ensure_t9_engine()
                        .commit_direct_symbol(&op.to_string());
                    need_relayout = true;
                }
                NineGridHit::SymbolCat(cat_idx) if is_tap => {
                    let eng = self.ensure_t9_engine();
                    if cat_idx < SYMBOL_CATEGORIES.len() {
                        eng.symbol_cat_idx = cat_idx;
                        eng.symbol_page = 0;
                        need_relayout = true;
                    }
                }
                NineGridHit::SymbolCell(s_idx) if is_tap => {
                    let eng = self.ensure_t9_engine();
                    if let Some(&(_, list)) = SYMBOL_CATEGORIES.get(eng.symbol_cat_idx) {
                        if let Some(&sym) = list.get(s_idx) {
                            t9_out = eng.commit_direct_symbol(sym);
                            typing_cadence_update = Some(Some(now));
                            need_relayout = true;
                        }
                    }
                }
                NineGridHit::SymbolPagePrev if is_tap => {
                    let eng = self.ensure_t9_engine();
                    eng.symbol_page = eng.symbol_page.saturating_sub(1);
                    need_relayout = true;
                }
                NineGridHit::SymbolPageNext if is_tap => {
                    let eng = self.ensure_t9_engine();
                    let total = SYMBOL_CATEGORIES
                        .get(eng.symbol_cat_idx)
                        .map(|x| x.1.len())
                        .unwrap_or(0);
                    if (eng.symbol_page + 1) * 16 < total {
                        eng.symbol_page += 1;
                        need_relayout = true;
                    }
                }
                NineGridHit::ClearOrAuxBtn if is_tap || is_key_tap => {
                    let eng = self.ensure_t9_engine();
                    if eng.sub_mode == T9SubMode::Num123 {
                        t9_out = eng.commit_direct_symbol("=");
                    } else if eng.is_composing() {
                        eng.clear_composition();
                    } else {
                        t9_out = eng.commit_direct_symbol("/");
                    }
                    typing_cadence_update = Some(Some(now));
                    need_relayout = true;
                }
                NineGridHit::SeparatorBtn if is_tap || is_key_tap => {
                    let eng = self.ensure_t9_engine();
                    if eng.sub_mode == T9SubMode::Num123 {
                        t9_out = eng.commit_direct_symbol(".");
                    } else {
                        t9_out = eng.on_separator_or_apostrophe();
                    }
                    typing_cadence_update = Some(Some(now));
                    need_relayout = true;
                }
                NineGridHit::SymbolsToggleBtn if is_tap => {
                    t9_out = self.ensure_t9_engine().toggle_symbols();
                    need_relayout = true;
                }
                NineGridHit::Num123ToggleBtn if is_tap => {
                    t9_out = self.ensure_t9_engine().toggle_num123();
                    need_relayout = true;
                }
                NineGridHit::LangToggleBtn if is_tap => {
                    t9_out = self.ensure_t9_engine().toggle_zh_en();
                    need_relayout = true;
                }
                NineGridHit::EnterBtn if is_tap || is_key_tap => {
                    t9_out = self.ensure_t9_engine().on_enter();
                    typing_cadence_update = Some(Some(now));
                    need_relayout = true;
                }
                _ => {}
            }
        }

        if let Some(next_ts) = typing_cadence_update {
            if let Some(ng) = &mut self.nine_grid_state {
                ng.last_typing_input_at = next_ts;
            }
        }

        if t9_out != T9Output::None {
            self.dispatch_t9_output(t9_out, conn, qh);
        }
        if need_relayout {
            self.refresh_nine_grid_layout();
        }
    }

    #[allow(dead_code)]
    fn on_nine_grid_touch_cancel(&mut self) {
        if let Some(ng) = &mut self.nine_grid_state {
            ng.touches.clear();
            ng.header_grab = None;
            ng.resize_grab = None;
            ng.gesture.reset();
            ng.window.needs_redraw = true;
        }
    }

    fn on_nine_grid_scroll_steps(&mut self, steps: i32, in_left_col: bool) {
        if steps == 0 {
            return;
        }
        let eng = self.ensure_t9_engine();
        if in_left_col && !eng.filters.is_empty() {
            let page_n = if eng.sub_mode == T9SubMode::EnT9 { 3 } else { 4 };
            if steps > 0 {
                let max_off = eng.filters.len().saturating_sub(1);
                eng.filter_scroll_offset =
                    (eng.filter_scroll_offset + (steps as usize) * page_n).min(max_off);
            } else {
                eng.filter_scroll_offset = eng
                    .filter_scroll_offset
                    .saturating_sub(((-steps) as usize) * page_n);
            }
        } else if eng.sub_mode == T9SubMode::Symbols {
            let total = SYMBOL_CATEGORIES
                .get(eng.symbol_cat_idx)
                .map(|x| x.1.len())
                .unwrap_or(0);
            let max_p = total.saturating_sub(1) / 16;
            if steps > 0 {
                eng.symbol_page = (eng.symbol_page + (steps as usize)).min(max_p);
            } else {
                eng.symbol_page = eng.symbol_page.saturating_sub((-steps) as usize);
            }
        } else if !eng.candidates.is_empty() {
            let unit = if eng.expanded_candidates { 16usize } else { 2usize };
            let max_off = eng.candidates.len().saturating_sub(1);
            if steps > 0 {
                eng.candidate_scroll_offset =
                    (eng.candidate_scroll_offset + (steps as usize) * unit).min(max_off);
            } else {
                eng.candidate_scroll_offset = eng
                    .candidate_scroll_offset
                    .saturating_sub(((-steps) as usize) * unit);
            }
        }
        self.refresh_nine_grid_layout();
    }

    fn ensure_agent_window(
        &mut self,
        placement: PanelPlacement,
        qh: &QueueHandle<Self>,
    ) -> PanelPlacement {
        let show_kb_switch = self.modes.contains(ModeId::Keyboard);
        let show_mouse_switch = self.modes.contains(ModeId::Mouse);
        let p_count = self.config.agent.profiles.len().max(1);
        let profile_idx = self
            .agent_state
            .as_ref()
            .map(|ag| ag.profile_idx)
            .unwrap_or_else(|| self.persist.agent_profile_idx.unwrap_or(0))
            .min(p_count - 1);

        let init_scale = AgentPadLayout::clamp_scale_for_screen(
            &self.config.agent,
            placement.scale,
            self.screen_w,
            self.screen_h,
        );
        let effective_scale = if self
            .agent_state
            .as_ref()
            .and_then(|ag| ag.config_ui.as_ref())
            .is_some()
        {
            init_scale.max(1.15)
        } else {
            init_scale
        };
        let layout = AgentPadLayout::compute_full(
            &self.config.agent,
            effective_scale,
            profile_idx,
            show_kb_switch,
            self.modes.contains(ModeId::NineGrid),
            self.nine_grid_state.is_some(),
            show_mouse_switch,
        );
        let (ax, ay) = self.clamp_keyboard_pos(placement.x, placement.y, layout.width, layout.height);

        if let Some(ag) = &mut self.agent_state {
            if let Some(cu) = &mut ag.config_ui {
                cu.pre_config_scale = init_scale;
            }
            let nw = layout.width;
            let nh = layout.height;
            ag.layout = layout;
            ag.window.request_resize_and_move(nw, nh, ax, ay);
            ag.window.needs_redraw = true;
            return PanelPlacement {
                x: ax,
                y: ay,
                scale: init_scale,
            };
        }

        if let Some(win) = self.create_overlay_window(
            SurfaceRole::Agent,
            "gesturegear-agent",
            qh,
            ax,
            ay,
            layout.width,
            layout.height,
        ) {
            self.agent_state = Some(AgentPadState {
                window: win,
                layout,
                profile_idx,
                touches: HashMap::new(),
                header_grab: None,
                resize_grab: None,
                repeat_state: None,
                card_flash: None,
                voice_flash: None,
                voice_touch_id: None,
                scroll_indicator_y: None,
                scroll_detent_acc: 0.0,
                config_ui: None,
                inline_edit_mode: false,
                last_resize_tap_at: None,
            });
        }

        PanelPlacement {
            x: ax,
            y: ay,
            scale: init_scale,
        }
    }

    fn apply_agent_scale(&mut self, desired_scale: f32, persist_immediately: bool) {
        let show_kb_switch = self.modes.contains(ModeId::Keyboard);
        let show_mouse_switch = self.modes.contains(ModeId::Mouse);
        let clamped_scale = AgentPadLayout::clamp_scale_for_screen(
            &self.config.agent,
            desired_scale,
            self.screen_w,
            self.screen_h,
        );

        let Some(ag_ref) = &self.agent_state else {
            return;
        };
        if (ag_ref.layout.scale - clamped_scale).abs() < 0.004 {
            if persist_immediately {
                if let Some(ag) = &mut self.agent_state {
                    if let Some(cu) = &mut ag.config_ui {
                        cu.pre_config_scale = ag.layout.scale;
                    }
                }
                self.save_current_layout_geometry();
            }
            return;
        }

        let p_idx = ag_ref.profile_idx;
        let new_layout = AgentPadLayout::compute_full(
            &self.config.agent,
            clamped_scale,
            p_idx,
            show_kb_switch,
            self.modes.contains(ModeId::NineGrid),
            self.nine_grid_state.is_some(),
            show_mouse_switch,
        );
        let cur_x = ag_ref.window.pos.target_x;
        let cur_y = ag_ref.window.pos.target_y;
        let (nx, ny) = self.clamp_keyboard_pos(cur_x, cur_y, new_layout.width, new_layout.height);

        if let Some(ag) = &mut self.agent_state {
            let nw = new_layout.width;
            let nh = new_layout.height;
            ag.layout = new_layout;
            if persist_immediately {
                if let Some(cu) = &mut ag.config_ui {
                    cu.pre_config_scale = clamped_scale;
                }
            }
            ag.window.request_resize_and_move(nw, nh, nx, ny);
            ag.window.needs_redraw = true;
        }

        if persist_immediately {
            self.save_current_layout_geometry();
        }
    }

    fn switch_agent_profile(&mut self, new_idx: usize) {
        let p_count = self.config.agent.profiles.len();
        if p_count == 0 || new_idx >= p_count {
            return;
        }
        let show_kb_switch = self.modes.contains(ModeId::Keyboard);
        let show_t9_switch = self.modes.contains(ModeId::NineGrid);
        let t9_open = self.nine_grid_state.is_some();
        let show_mouse_switch = self.modes.contains(ModeId::Mouse);
        if let Some(ag) = &mut self.agent_state {
            if ag.profile_idx == new_idx {
                return;
            }
            ag.profile_idx = new_idx;
            ag.repeat_state = None;
            ag.card_flash = None;
            ag.layout = AgentPadLayout::compute_full(
                &self.config.agent,
                ag.layout.scale,
                new_idx,
                show_kb_switch,
                show_t9_switch,
                t9_open,
                show_mouse_switch,
            );
            ag.window.needs_redraw = true;
        }
        self.persist.agent_profile_idx = Some(new_idx);
        self.persist.save();
    }

    fn is_voice_tap_mode(&self) -> bool {
        self.config
            .agent
            .voice_mode
            .trim()
            .eq_ignore_ascii_case("tap")
    }

    /// 触发语音键按下：
    /// - `"tap"` 模式：点按一次语音键并切换持续录音高亮态，返回 `false`（松手时不释放）
    /// - `"hold"` 模式：按住语音键，返回 `true`（松手时释放）
    fn trigger_voice_down(&mut self, conn: &Connection, qh: &QueueHandle<Self>) -> bool {
        if self.is_external_secure_input() {
            self.abort_active_voice_recording(Some(conn));
            return false;
        }
        let voice_key = self.config.agent.voice_key.clone();
        if self.is_voice_tap_mode() {
            if tap_voice_key(&mut self.input_engine, conn, &voice_key) {
                self.voice_tap_recording = !self.voice_tap_recording;
                self.context_engine.voice_recording_active = self.voice_tap_recording;
                if let Some(ag) = &mut self.agent_state {
                    ag.window.needs_redraw = true;
                }
                if let Some(tp) = &mut self.trackpad_state {
                    tp.window.needs_redraw = true;
                }
                self.reevaluate_cached_context(qh);
            }
            false
        } else {
            if self.voice_tap_recording {
                self.voice_tap_recording = false;
                self.context_engine.voice_recording_active = false;
            }
            press_voice_key(&mut self.input_engine, conn, &voice_key)
        }
    }

    fn cancel_voice_tap_recording_if_active(&mut self, conn: Option<&Connection>) {
        if self.voice_tap_recording {
            self.voice_tap_recording = false;
            self.context_engine.voice_recording_active = false;
            if let Some(c) = conn {
                let voice_key = self.config.agent.voice_key.clone();
                let _ = tap_voice_key(&mut self.input_engine, c, &voice_key);
            }
            if let Some(ag) = &mut self.agent_state {
                ag.window.needs_redraw = true;
            }
            if let Some(tp) = &mut self.trackpad_state {
                tp.window.needs_redraw = true;
            }
        }
    }

    fn set_voice_key_capture(&mut self, active: bool) {
        if self.capturing_voice_key == active {
            return;
        }
        self.capturing_voice_key = active;
        #[cfg(target_os = "macos")]
        unsafe {
            crate::macos::gg_macos_set_key_capture_active(active);
        }
        self.sync_settings_view_meta();
    }

    fn apply_captured_voice_key(&mut self, spec: String) {
        self.set_voice_key_capture(false);
        if self.config.agent.voice_key != spec {
            self.config.agent.voice_key = spec;
            self.save_config_file();
        }
        self.refresh_agent_layout();
        self.sync_settings_view_meta();
        self.flash_settings_saved();
    }

    fn sync_settings_view_meta(&mut self) {
        let short_key = format_voice_key_short(&self.config.agent.voice_key);
        let mode_tap = self.is_voice_tap_mode();
        let capturing = self.capturing_voice_key;
        let hidden = self.ball_hidden;
        let t9_open = self.nine_grid_state.is_some();
        let edge_cfg = self.config.edge_gesture.clone();
        let theme_preset = self.config.theme.preset.clone();
        let panel_alpha = self.config.theme.panel_alpha;
        let ball_diameter = self.config.ball_diameter;
        let global_radial = self.config.radial.items.clone();
        let radial_text_dir = self.config.radial.normalized_text_direction();
        let autostart_state = crate::autostart::query_state();
        Self::sync_platform_tray_autostart(autostart_state.is_enabled());
        let t9_en = matches!(
            self.config
                .nine_grid
                .default_sub_mode
                .trim()
                .to_ascii_lowercase()
                .as_str(),
            "en" | "english"
        );
        let t9_flick = self.config.nine_grid.flick_up_number;
        if let Some(st) = &mut self.settings_state {
            st.view.voice_key_short = short_key;
            st.view.voice_mode_tap = mode_tap;
            st.view.capturing_voice_key = capturing;
            st.view.ball_hidden = hidden;
            st.view.autostart_state = autostart_state;
            if autostart_state.is_enabled() {
                st.view.autostart_error = None;
            }
            st.view.nine_grid_open = t9_open;
            st.view.edge_cfg = edge_cfg;
            st.view.theme_preset = theme_preset;
            st.view.panel_alpha = panel_alpha;
            st.view.ball_diameter = ball_diameter;
            st.view.global_radial_items = global_radial;
            st.view.radial_text_direction = radial_text_dir;
            st.view.t9_default_en = t9_en;
            st.view.t9_flick_num = t9_flick;
            st.view.trackpad.clone_from(&self.config.trackpad);
            st.window.needs_redraw = true;
        }
    }

    #[cfg(target_os = "macos")]
    fn refresh_autostart_ui_state(&mut self) {
        let state = crate::autostart::query_state();
        Self::sync_platform_tray_autostart(state.is_enabled());
        if let Some(st) = &mut self.settings_state {
            if st.view.autostart_state != state {
                st.view.autostart_state = state;
                if state.is_enabled() {
                    st.view.autostart_error = None;
                }
                st.window.needs_redraw = true;
            }
        }
    }

    fn apply_autostart_enabled(&mut self, enabled: bool) {
        match crate::autostart::set_enabled(enabled) {
            Ok(state) => {
                Self::sync_platform_tray_autostart(state.is_enabled());
                if let Some(st) = &mut self.settings_state {
                    st.view.autostart_state = state;
                    st.view.autostart_error = None;
                    st.window.needs_redraw = true;
                }
                self.flash_settings_saved();
            }
            Err(err) => {
                eprintln!("[gesturegear] 设置开机自启失败: {}", err);
                let state = crate::autostart::query_state();
                Self::sync_platform_tray_autostart(state.is_enabled());
                if let Some(st) = &mut self.settings_state {
                    st.view.autostart_state = state;
                    st.view.autostart_error = Some(err);
                    st.window.needs_redraw = true;
                }
            }
        }
    }

    fn sync_platform_tray_ball_hidden(hidden: bool) {
        #[cfg(target_os = "macos")]
        unsafe {
            crate::macos::gg_macos_set_tray_ball_hidden(hidden);
        }
        #[cfg(target_os = "linux")]
        crate::linux_tray::set_tray_ball_hidden(hidden);
    }

    fn sync_platform_tray_autostart(enabled: bool) {
        #[cfg(target_os = "macos")]
        unsafe {
            crate::macos::gg_macos_set_tray_autostart_enabled(enabled);
        }
        #[cfg(target_os = "linux")]
        crate::linux_tray::set_tray_autostart_enabled(enabled);
    }

    fn sync_platform_tray_update_label(label: &str) {
        #[cfg(target_os = "macos")]
        unsafe {
            crate::macos::gg_macos_set_tray_update_label(label.as_ptr(), label.len());
        }
        #[cfg(target_os = "linux")]
        crate::linux_tray::set_tray_update_label(label);
    }

    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub fn is_ball_hidden(&self) -> bool {
        self.ball_hidden
    }

    pub fn handle_tray_event(
        &mut self,
        ev: crate::linux_tray::TrayEvent,
        conn: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        use crate::linux_tray::TrayEvent;
        match ev {
            TrayEvent::TogglePanel => {
                if self.ball_hidden {
                    self.set_ball_hidden(false, Some(conn), qh);
                }
                self.quick_ring_open = false;
                self.close_radial_menu();
                self.toggle_last_panel_layout(qh);
                self.reevaluate_cached_context(qh);
            }
            TrayEvent::ToggleHideBall => {
                let next = !self.ball_hidden;
                self.set_ball_hidden(next, Some(conn), qh);
            }
            TrayEvent::ToggleAutostart => {
                let cur = crate::autostart::query_state().is_enabled();
                self.apply_autostart_enabled(!cur);
            }
            TrayEvent::OpenSettings => {
                self.close_radial_menu();
                self.open_settings_center(qh, false);
            }
            TrayEvent::CheckUpdate => {
                self.close_radial_menu();
                self.open_settings_at_nav(qh, SettingsNavTarget::Updates, true);
                self.updater.check_for_updates_async();
            }
            TrayEvent::ResetPos => {
                if self.ball_hidden {
                    self.set_ball_hidden(false, Some(conn), qh);
                }
                self.reset_all_positions(conn, qh);
            }
        }
    }

    pub fn set_ball_hidden(
        &mut self,
        hidden: bool,
        conn: Option<&Connection>,
        qh: &QueueHandle<Self>,
    ) {
        if self.ball_hidden == hidden {
            return;
        }
        self.ball_hidden = hidden;
        Self::sync_platform_tray_ball_hidden(hidden);

        if hidden {
            self.ball_gesture = BallGesture::Idle;
            self.ball_press_from_ring_hub = false;
            self.quick_ring_open = false;
            self.quick_ring_anchor = None;
            self.last_ball_tap_at = None;
            self.close_radial_menu();
            self.selection_handles_state = None;
            self.dismiss_context_bar();
            self.last_context_ball_visual = None;
            self.disarm_touch_select();
            self.cancel_voice_tap_recording_if_active(conn);
            self.collapse_all_panels();
            #[cfg(target_os = "macos")]
            if let Some(bw) = &self.ball_win {
                unsafe {
                    crate::macos::gg_macos_window_set_visible(bw.handle, false);
                }
            }
            #[cfg(target_os = "linux")]
            {
                self.ball_win = None;
            }
        } else {
            #[cfg(target_os = "macos")]
            if let Some(bw) = &mut self.ball_win {
                unsafe {
                    crate::macos::gg_macos_window_set_visible(bw.handle, true);
                }
                bw.needs_redraw = true;
            }
            #[cfg(target_os = "linux")]
            if self.ball_win.is_none() {
                let bsize = self.ball_surface_size();
                let default_x = (self.screen_w as i32 - bsize as i32 - 200).max(8);
                let default_y = ((self.screen_h as i32) * 2 / 5)
                    .clamp(40, (self.screen_h as i32 - bsize as i32 - 12).max(40));
                let (bx, by) = self.clamp_ball_pos(
                    self.persist.ball_x.unwrap_or(default_x),
                    self.persist.ball_y.unwrap_or(default_y),
                );
                self.ball_win = self.create_overlay_window(
                    SurfaceRole::Ball,
                    "gesturegear-ball",
                    qh,
                    bx,
                    by,
                    bsize,
                    bsize,
                );
            }
            self.refresh_platform_context(qh);
        }
        self.sync_settings_view_meta();
    }

    fn disarm_touch_select(&mut self) {
        #[cfg(target_os = "macos")]
        unsafe {
            if crate::macos::gg_macos_get_touch_select_armed() {
                crate::macos::gg_macos_set_touch_select_armed(false);
            }
        }
        self.context_engine.last_snapshot.touch_select_armed = false;
    }

    fn release_trackpad_voice(&mut self, conn: Option<&Connection>) {
        let was_active = if let Some(tp) = &mut self.trackpad_state {
            tp.voice_touch_id.take().is_some()
        } else {
            false
        };
        if was_active {
            if let Some(tp) = &mut self.trackpad_state {
                tp.voice_flash_until = Some(Instant::now() + Duration::from_millis(160));
                tp.window.needs_redraw = true;
            }
            release_voice_key(&mut self.input_engine, conn);
        }
    }

    fn refresh_trackpad_zones(&mut self, qh: &QueueHandle<Self>) {
        let Some(tp) = &self.trackpad_state else {
            return;
        };
        // 快捷栏向上展开，尽量保持手势区和底部鼠标键的屏幕位置。
        let (scale, _, h) = self.measure_panel_size(ModeId::Mouse, tp.zones.scale as f32);
        let placement = PanelPlacement {
            x: tp.window.pos.target_x,
            y: tp.window.pos.target_y + tp.zones.height.round() as i32 - h as i32,
            scale,
        };
        self.ensure_trackpad_window(placement, qh);
    }

    fn release_agent_voice(&mut self, conn: Option<&Connection>) {
        let was_active = if let Some(ag) = &mut self.agent_state {
            ag.voice_touch_id.take().is_some()
        } else {
            false
        };
        if was_active {
            if let Some(ag) = &mut self.agent_state {
                ag.voice_flash = Some(Instant::now() + Duration::from_millis(180));
                ag.window.needs_redraw = true;
            }
        }
        release_voice_key(&mut self.input_engine, conn);
    }

    fn save_config_file(&self) {
        if let Err(e) = self.config.save_to_path(&self.config_path) {
            eprintln!(
                "[gesturegear] 保存配置文件 {} 失败: {}",
                self.config_path.display(),
                e
            );
        }
    }

    fn refresh_agent_layout(&mut self) {
        let show_kb_switch = self.modes.contains(ModeId::Keyboard);
        let show_t9_switch = self.modes.contains(ModeId::NineGrid);
        let t9_open = self.nine_grid_state.is_some();
        let show_mouse_switch = self.modes.contains(ModeId::Mouse);
        let Some(ag) = &self.agent_state else {
            return;
        };
        let scale = ag.layout.scale;
        let pidx = ag.profile_idx;
        let cur_x = ag.window.pos.target_x;
        let cur_y = ag.window.pos.target_y;
        let new_layout = AgentPadLayout::compute_full(
            &self.config.agent,
            scale,
            pidx,
            show_kb_switch,
            show_t9_switch,
            t9_open,
            show_mouse_switch,
        );
        let (nx, ny) =
            self.clamp_keyboard_pos(cur_x, cur_y, new_layout.width, new_layout.height);
        if let Some(ag) = &mut self.agent_state {
            let nw = new_layout.width;
            let nh = new_layout.height;
            ag.layout = new_layout;
            ag.window.request_resize_and_move(nw, nh, nx, ny);
            ag.window.needs_redraw = true;
        }
    }

    fn map_flat_agent_card_to_zone(&self, profile_idx: usize, flat_idx: usize) -> Option<(ZoneSel, usize)> {
        let p_count = self.config.agent.profiles.len();
        if p_count == 0 {
            return None;
        }
        let profile = &self.config.agent.profiles[profile_idx.min(p_count - 1)];
        let left_len = profile.left_zone.items.len();
        if flat_idx < left_len {
            return Some((ZoneSel::Left, flat_idx));
        }
        let mut rem = flat_idx - left_len;
        for (zi, z) in profile.zones.iter().enumerate() {
            if rem < z.items.len() {
                return Some((ZoneSel::Main(zi), rem));
            }
            rem -= z.items.len();
        }
        None
    }

    fn open_agent_config_ui(&mut self, qh: &QueueHandle<Self>) {
        self.open_agent_config_ui_at(None, qh);
    }

    fn open_agent_config_ui_at(
        &mut self,
        focus_card: Option<(ZoneSel, usize)>,
        _qh: &QueueHandle<Self>,
    ) {
        let Some((profile_idx, cur_scale)) = self.agent_state.as_ref().and_then(|ag| {
            if ag.config_ui.is_none() {
                Some((ag.profile_idx, ag.layout.scale))
            } else {
                None
            }
        }) else {
            return;
        };
        let mut cu = ConfigUiState::new(profile_idx, cur_scale);
        if let Some((zone_sel, local_idx)) = focus_card {
            cu.zone_sel = zone_sel;
            cu.card_idx = local_idx;
            cu.list_scroll = local_idx.saturating_sub(2);
        }
        cu.ensure_indices(&self.config.agent);
        if let Some(ag) = &mut self.agent_state {
            ag.inline_edit_mode = false;
            ag.config_ui = Some(cu);
            ag.repeat_state = None;
            ag.card_flash = None;
            ag.window.needs_redraw = true;
        }
        let target = cur_scale.max(1.15);
        self.apply_agent_scale(target, false);
    }

    fn close_config_text_keyboard(&mut self) {
        if self
            .keyboard_state
            .as_ref()
            .map(|k| k.aux_config_input)
            .unwrap_or(false)
        {
            self.keyboard_state = None;
            #[cfg(target_os = "macos")]
            self.prune_orphaned_mac_direct_touches();
        }
    }

    fn finish_agent_config_text_edit(&mut self) {
        let mut changed = false;
        if let Some(ag) = &mut self.agent_state {
            if let Some(cu) = &mut ag.config_ui {
                changed = cu.commit_edit(&mut self.config.agent);
                ag.window.needs_redraw = true;
            }
        }
        self.close_config_text_keyboard();
        if changed {
            self.save_config_file();
        }
        self.recheck_secure_input_after_internal_edit(None);
    }

    fn open_config_text_keyboard(&mut self, qh: &QueueHandle<Self>) {
        // 若用户已经同屏展开了九宫格输入法，直接复用九宫格手打中英文写入内部配置框！
        if let Some(ng) = &mut self.nine_grid_state {
            ng.window.needs_redraw = true;
            return;
        }
        // 若用户已经同屏展开了真实 87 键键盘（或临时配置键盘），直接复用当前键盘输入而不覆盖
        if let Some(kb) = &mut self.keyboard_state {
            kb.repeat_state = None;
            kb.window.needs_redraw = true;
            self.input_engine.release_all_vk_keys();
            return;
        }
        let scale = KeyboardLayout::clamp_scale_for_screen(
            0.82,
            self.screen_w,
            self.screen_h,
            0,
            false,
        );
        let layout = KeyboardLayout::compute(scale, 0, false)
            .with_agent_switch(false)
            .with_settings(false);
        let x = ((self.screen_w as i32 - layout.width as i32) / 2).max(6);
        let y = (self.screen_h as i32 - layout.height as i32 - 8).max(6);
        let Some(win) = self.create_overlay_window(
            SurfaceRole::Keyboard,
            "gesturegear-config-kb",
            qh,
            x,
            y,
            layout.width,
            layout.height,
        ) else {
            return;
        };
        self.keyboard_state = Some(KeyboardState {
            window: win,
            layout,
            modifiers: ModifierBank::with_system_settings(),
            touches: HashMap::new(),
            header_grab: None,
            resize_grab: None,
            repeat_state: None,
            shortcut_flash: None,
            aux_config_input: true,
            last_resize_tap_at: None,
        });
    }

    fn close_agent_config_ui(&mut self, qh: &QueueHandle<Self>) {
        let Some(mut cu) = self
            .agent_state
            .as_mut()
            .and_then(|ag| ag.config_ui.take())
        else {
            return;
        };
        let changed = cu.commit_edit(&mut self.config.agent);
        let pre_scale = cu.pre_config_scale;
        let pidx = cu.profile_idx;
        self.close_config_text_keyboard();
        let p_count = self.config.agent.profiles.len().max(1);
        let pidx = pidx.min(p_count - 1);
        if let Some(ag) = &mut self.agent_state {
            ag.profile_idx = pidx;
            ag.repeat_state = None;
            ag.card_flash = None;
            ag.window.needs_redraw = true;
        }
        self.persist.agent_profile_idx = Some(pidx);
        self.persist.save();
        self.apply_agent_scale(pre_scale, false);
        self.refresh_agent_layout();
        // 配置修改可能导致高亮/位置变化，立即重绘
        if let Some(ag) = &mut self.agent_state {
            ag.window.needs_redraw = true;
        }
        if changed {
            self.save_config_file();
        }
        self.recheck_secure_input_after_internal_edit(Some(qh));
    }

    fn handle_agent_config_hit(&mut self, hit: ConfigHit, qh: &QueueHandle<Self>) {
        let Some(ag) = &mut self.agent_state else {
            return;
        };
        let Some(cu) = &mut ag.config_ui else {
            return;
        };
        cu.ensure_indices(&self.config.agent);
        let mut res = apply_config_hit(hit, &mut self.config.agent, cu);
        if res.changed {
            cu.saved_flash_until = Some(Instant::now() + SAVED_FLASH);
        }
        ag.window.needs_redraw = true;
        // 若当前选中卡片滚动出可视区域则自动滚动跟随
        let scroll_update = if let Some(cu_ref) = &ag.config_ui {
            let agent_cfg = &self.config.agent;
            let l = ConfigUiLayout::compute(agent_cfg, cu_ref, &ag.layout);
            let selected_visible = l
                .card_rects
                .iter()
                .any(|(i, _)| *i == cu_ref.card_idx);
            if selected_visible {
                None
            } else {
                let visible = l.card_rects.len().max(1);
                let max_scroll = cu_ref
                    .selected_zone(agent_cfg)
                    .map(|z| z.items.len().saturating_sub(visible))
                    .unwrap_or(0);
                Some(
                    cu_ref
                        .card_idx
                        .saturating_sub(visible.saturating_sub(1))
                        .min(max_scroll),
                )
            }
        } else {
            None
        };
        if let Some(scroll) = scroll_update {
            if let Some(cu_mut) = &mut ag.config_ui {
                cu_mut.list_scroll = scroll;
            }
        }
        let need_open_kb = res.start_edit.is_some();
        let need_close = res.close;
        if res.changed {
            self.save_config_file();
            if matches!(
                hit,
                ConfigHit::VoiceModeToggle | ConfigHit::VoicePreset(_) | ConfigHit::VoiceCustom
            ) {
                self.refresh_agent_layout();
                self.sync_settings_view_meta();
            }
        }
        if need_open_kb {
            self.open_config_text_keyboard(qh);
            // 刚进入编辑字段时已有内容需要按光标位置展示（保持简单直接从末尾追加）
        }
        if need_close {
            self.close_agent_config_ui(qh);
        }
        let _ = &mut res;
    }

    fn ensure_trackpad_window(
        &mut self,
        placement: PanelPlacement,
        qh: &QueueHandle<Self>,
    ) -> PanelPlacement {
        let show_kb_switch = self.modes.contains(ModeId::Keyboard);
        let show_agent_switch = self.modes.contains(ModeId::Agent);
        let init_scale = TrackpadZones::clamp_scale_for_screen(
            &self.config.trackpad,
            placement.scale,
            self.screen_w,
            self.screen_h,
        );
        let mut zones = TrackpadZones::compute_all_switches(
            &self.config.trackpad,
            init_scale,
            show_kb_switch,
            self.modes.contains(ModeId::NineGrid),
            self.nine_grid_state.is_some(),
            show_agent_switch,
        );
        let tw = zones.width.round() as u32;
        let th = zones.height.round() as u32;
        let (tx, ty) = self.clamp_rect_pos(placement.x, placement.y, tw as i32, th as i32);

        if let Some(tp) = &mut self.trackpad_state {
            // 布局或动作更新期间按住的旧按键不能触发同一位置的新动作。
            tp.touches.retain(|_, p| !p.zone.is_shortcut());
            zones.preserve_shortcut_page(&tp.zones);
            tp.zones = zones;
            tp.window.request_resize_and_move(tw, th, tx, ty);
            tp.window.needs_redraw = true;
            return PanelPlacement {
                x: tx,
                y: ty,
                scale: init_scale,
            };
        }

        self.input_engine.on_enter_mouse_mode();
        if let Some(win) = self.create_overlay_window(
            SurfaceRole::Trackpad,
            "gesturegear-trackpad",
            qh,
            tx,
            ty,
            tw,
            th,
        ) {
            self.trackpad_state = Some(TrackpadState {
                window: win,
                zones,
                touches: HashMap::new(),
                header_grab: None,
                resize_grab: None,
                two_finger_gesture: false,
                two_finger_start: None,
                two_finger_last_center: None,
                two_finger_moved: 0.0,
                last_single_tap: None,
                last_drag_activity: Instant::now(),
                double_tap_dragging: false,
                btn_left_finger_held: false,
                right_flash_until: None,
                #[cfg(target_os = "macos")]
                screenshot: None,
                voice_touch_id: None,
                voice_flash_until: None,
                touch_indicator: None,
                last_resize_tap_at: None,
            });
            let open_now = Instant::now();
            self.last_pad_touch_ended_at = Some(open_now);
            self.cursor_locator_disrupted = false;
            self.pad_cursor_sliding = false;
            self.cursor_shake_detector.reset();
            self.sync_cursor_beacon_overlay(open_now, true, true, qh);
        }

        PanelPlacement {
            x: tx,
            y: ty,
            scale: init_scale,
        }
    }

    fn close_cursor_beacon(&mut self) {
        self.cursor_beacon_state = None;
        self.pad_cursor_sliding = false;
        self.cursor_shake_detector.reset();
    }

    fn note_cursor_locator_disrupted(&mut self) {
        if self.trackpad_state.is_some() {
            self.cursor_locator_disrupted = true;
        }
    }

    fn resolve_locator_cursor_pos(&mut self, query_platform: bool) -> Option<(f64, f64)> {
        #[cfg(target_os = "macos")]
        {
            if query_platform {
                self.input_engine.sync_direct_touch_target();
            }
            Some(self.input_engine.ensure_external_target())
        }
        #[cfg(target_os = "linux")]
        {
            if query_platform {
                if let Some((gx, gy)) = crate::input::hypr_cursor_pos() {
                    let lx = gx - self.output_x as f64;
                    let ly = gy - self.output_y as f64;
                    if lx >= -4.0
                        && ly >= -4.0
                        && lx <= self.screen_w as f64 + 4.0
                        && ly <= self.screen_h as f64 + 4.0
                    {
                        let clamped = (
                            lx.clamp(0.0, self.screen_w as f64),
                            ly.clamp(0.0, self.screen_h as f64),
                        );
                        self.linux_cursor_estimate = Some(clamped);
                        return Some(clamped);
                    }
                    self.linux_cursor_estimate = None;
                    return None;
                }
            }
            Some(*self.linux_cursor_estimate.get_or_insert((
                self.screen_w as f64 * 0.5,
                self.screen_h as f64 * 0.5,
            )))
        }
    }

    fn hide_cursor_beacon_visual(&mut self) {
        if let Some(cb) = &mut self.cursor_beacon_state {
            cb.beacon_started_at = None;
            cb.halo_idle_since = None;
            if cb.visual.is_visible() || !cb.visual_cleared {
                cb.visual.beacon_progress = None;
                cb.visual.show_halo = false;
                cb.visual.halo_dimmed = false;
                cb.window.needs_redraw = true;
            }
        }
    }

    fn sync_cursor_beacon_overlay(
        &mut self,
        now: Instant,
        trigger_beacon: bool,
        query_platform: bool,
        qh: &QueueHandle<Self>,
    ) {
        let mode = self.config.trackpad.locator_mode();
        if self.trackpad_state.is_none() || mode == TrackpadCursorLocatorMode::Off {
            self.close_cursor_beacon();
            return;
        }

        let want_beacon = trigger_beacon && mode.has_beacon();
        let has_pad_finger = self.trackpad_state.as_ref().is_some_and(|tp| {
            tp.touches
                .values()
                .any(|p| p.zone == TrackpadHit::MainPad)
        });
        let want_halo = mode.has_halo() && !self.pad_cursor_sliding && !has_pad_finger;
        let beacon_in_flight = self
            .cursor_beacon_state
            .as_ref()
            .is_some_and(|cb| cb.beacon_started_at.is_some());

        if !want_beacon && !want_halo && !beacon_in_flight {
            self.hide_cursor_beacon_visual();
            return;
        }

        let Some((cx, cy)) = self.resolve_locator_cursor_pos(query_platform) else {
            self.hide_cursor_beacon_visual();
            return;
        };
        let (wx, wy, lcx, lcy) = cursor_beacon_window_placement(
            cx,
            cy,
            self.screen_w,
            self.screen_h,
            cfg!(target_os = "linux"),
        );

        if self.cursor_beacon_state.is_none() {
            let Some(win) = self.create_overlay_window_with_input(
                SurfaceRole::CursorBeacon,
                "gesturegear-cursor-beacon",
                qh,
                wx,
                wy,
                CURSOR_BEACON_WIN_SIZE,
                CURSOR_BEACON_WIN_SIZE,
                true,
            ) else {
                return;
            };
            self.cursor_beacon_state = Some(CursorBeaconState {
                window: win,
                visual: CursorBeaconVisual {
                    local_cx: lcx,
                    local_cy: lcy,
                    beacon_progress: None,
                    show_halo: false,
                    halo_dimmed: false,
                },
                beacon_started_at: None,
                halo_idle_since: None,
                visual_cleared: false,
            });
        }

        if let Some(cb) = &mut self.cursor_beacon_state {
            cb.window.pos.target_x = wx;
            cb.window.pos.target_y = wy;
            cb.visual.local_cx = lcx;
            cb.visual.local_cy = lcy;
            if want_beacon {
                cb.beacon_started_at = Some(now);
                cb.visual.beacon_progress = Some(0.0);
            }
            if want_halo {
                if !cb.visual.show_halo {
                    cb.halo_idle_since = Some(now);
                    cb.visual.halo_dimmed = false;
                }
                cb.visual.show_halo = true;
            } else {
                cb.visual.show_halo = false;
                cb.halo_idle_since = None;
                cb.visual.halo_dimmed = false;
            }
            cb.visual_cleared = false;
            cb.window.needs_redraw = true;
        }
    }

    fn on_trackpad_pad_fingers_idle(&mut self, now: Instant, qh: &QueueHandle<Self>) {
        self.last_pad_touch_ended_at = Some(now);
        self.pad_cursor_sliding = false;
        self.cursor_shake_detector.reset();
        // CGEventPost is asynchronous. Do not read the previous cursor location
        // back over the hotspot that was just committed.
        #[cfg(target_os = "macos")]
        let query_platform = !self.input_engine.finish_direct_move();
        #[cfg(target_os = "linux")]
        let query_platform = true;
        self.sync_cursor_beacon_overlay(now, false, query_platform, qh);
    }

    pub(crate) fn tick_cursor_beacon_timers(&mut self, now: Instant) {
        let mode = self.config.trackpad.locator_mode();
        if self.trackpad_state.is_none() || mode == TrackpadCursorLocatorMode::Off {
            self.close_cursor_beacon();
            return;
        }
        let Some(cb) = &mut self.cursor_beacon_state else {
            return;
        };
        if let Some(started) = cb.beacon_started_at {
            let elapsed = now.saturating_duration_since(started);
            let dur = Duration::from_millis(CURSOR_BEACON_DURATION_MS);
            if elapsed >= dur {
                cb.beacon_started_at = None;
                cb.visual.beacon_progress = None;
                cb.window.needs_redraw = true;
            } else {
                let p = (elapsed.as_secs_f32() / dur.as_secs_f32()).clamp(0.0, 1.0);
                cb.visual.beacon_progress = Some(p);
                cb.visual_cleared = false;
                cb.window.needs_redraw = true;
            }
        }
        if cb.beacon_started_at.is_none() && cb.visual.show_halo && !cb.visual.halo_dimmed {
            if let Some(since) = cb.halo_idle_since {
                if now.saturating_duration_since(since)
                    >= Duration::from_millis(CURSOR_HALO_DIM_AFTER_MS)
                {
                    cb.visual.halo_dimmed = true;
                    cb.window.needs_redraw = true;
                }
            }
        }
    }

    fn apply_trackpad_scale(&mut self, desired_scale: f32, persist_immediately: bool) {
        let show_kb_switch = self.modes.contains(ModeId::Keyboard);
        let show_agent_switch = self.modes.contains(ModeId::Agent);
        let clamped_scale = TrackpadZones::clamp_scale_for_screen(
            &self.config.trackpad,
            desired_scale,
            self.screen_w,
            self.screen_h,
        );

        let Some(tp_ref) = &self.trackpad_state else {
            return;
        };
        if (tp_ref.zones.scale as f32 - clamped_scale).abs() < 0.004 {
            if persist_immediately {
                self.save_current_layout_geometry();
            }
            return;
        }

        let mut new_zones = TrackpadZones::compute_all_switches(
            &self.config.trackpad,
            clamped_scale,
            show_kb_switch,
            self.modes.contains(ModeId::NineGrid),
            self.nine_grid_state.is_some(),
            show_agent_switch,
        );
        let cur_x = tp_ref.window.pos.target_x;
        let cur_y = tp_ref.window.pos.target_y;
        let nw = new_zones.width.round() as u32;
        let nh = new_zones.height.round() as u32;
        let (nx, ny) =
            self.clamp_rect_pos(cur_x, cur_y, nw as i32, nh as i32);

        if let Some(tp) = &mut self.trackpad_state {
            tp.touches.retain(|_, p| !p.zone.is_shortcut());
            new_zones.preserve_shortcut_page(&tp.zones);
            tp.zones = new_zones;
            tp.window.request_resize_and_move(nw, nh, nx, ny);
            tp.window.needs_redraw = true;
        }

        if persist_immediately {
            self.save_current_layout_geometry();
        }
    }

    fn open_settings_window(&mut self, qh: &QueueHandle<Self>) {
        self.open_settings_center(qh, false);
    }

    fn detect_active_settings_nav(&self) -> SettingsNavTarget {
        let snap = &self.context_engine.last_snapshot;
        if self.context_engine.window_mode_latched && snap.has_window {
            let idx = ALL_CONTEXT_SCENES
                .iter()
                .position(|&s| s == ContextSceneId::WindowControl)
                .unwrap_or(9);
            return SettingsNavTarget::BuiltinScene(idx);
        }
        if snap.is_editable_input {
            let idx = ALL_CONTEXT_SCENES
                .iter()
                .position(|&s| s == ContextSceneId::TextInput)
                .unwrap_or(8);
            return SettingsNavTarget::BuiltinScene(idx);
        }
        if snap.has_selected_text {
            let idx = ALL_CONTEXT_SCENES
                .iter()
                .position(|&s| s == ContextSceneId::TextSelection)
                .unwrap_or(7);
            return SettingsNavTarget::BuiltinScene(idx);
        }
        if !snap.is_finder {
            if let Some((app_idx, _)) = match_custom_app_scene(&self.config.smart_context, snap) {
                return SettingsNavTarget::AppScene(app_idx);
            }
        }
        let target_scene = if snap.is_finder {
            if snap.selected_file_count >= 2 {
                ContextSceneId::FinderMulti
            } else if snap.selected_file_count == 1 {
                let p = snap
                    .selected_paths
                    .first()
                    .map(|s| s.to_ascii_lowercase())
                    .unwrap_or_default();
                if p.contains("/.trash/") || p.ends_with("/.trash") {
                    ContextSceneId::FinderTrash
                } else if p.starts_with("/volumes/") && p.matches('/').count() <= 2 {
                    ContextSceneId::FinderVolume
                } else if p.ends_with(".zip")
                    || p.ends_with(".tar.gz")
                    || p.ends_with(".tgz")
                    || p.ends_with(".7z")
                    || p.ends_with(".rar")
                {
                    ContextSceneId::FinderArchive
                } else if std::path::Path::new(
                    snap.selected_paths.first().map(String::as_str).unwrap_or(""),
                )
                .is_dir()
                    && !p.ends_with(".app")
                {
                    ContextSceneId::FinderFolder
                } else {
                    ContextSceneId::FinderFile
                }
            } else if !snap.is_desktop_surface {
                if snap.current_dir.to_ascii_lowercase().contains("/.trash") {
                    ContextSceneId::FinderTrash
                } else {
                    ContextSceneId::FinderEmpty
                }
            } else {
                ContextSceneId::FinderFile
            }
        } else {
            ContextSceneId::FinderFile
        };

        let idx = ALL_CONTEXT_SCENES
            .iter()
            .position(|&s| s == target_scene)
            .unwrap_or(0);
        SettingsNavTarget::BuiltinScene(idx)
    }

    fn open_settings_center(&mut self, qh: &QueueHandle<Self>, focus_active_scene: bool) {
        let desired_nav = if focus_active_scene {
            self.detect_active_settings_nav()
        } else {
            self.last_settings_nav
        };
        self.open_settings_at_nav(qh, desired_nav, focus_active_scene);
    }

    fn open_settings_at_nav(
        &mut self,
        qh: &QueueHandle<Self>,
        desired_nav: SettingsNavTarget,
        force_switch_nav: bool,
    ) {
        if force_switch_nav && self.is_settings_editing() {
            self.close_config_text_keyboard();
        }
        if let Some(st) = &mut self.settings_state {
            if force_switch_nav {
                st.view.editing = None;
                st.view.nav = desired_nav;
                st.view.selected_item_idx = 0;
                st.view.active_scroll = 0;
                st.view.lib_scroll = 0;
                st.view.notes_scroll = 0;
                st.view.ensure_nav_visible(&self.config.smart_context);
                self.last_settings_nav = st.view.nav;
                st.layout = SettingsUiLayout::compute(
                    self.screen_w,
                    self.screen_h,
                    &self.config.smart_context,
                    &st.view,
                );
            }
            st.window.needs_redraw = true;
            self.sync_settings_view_meta();
            return;
        }

        let t9_en = matches!(
            self.config
                .nine_grid
                .default_sub_mode
                .trim()
                .to_ascii_lowercase()
                .as_str(),
            "en" | "english"
        );
        let autostart_state = crate::autostart::query_state();
        Self::sync_platform_tray_autostart(autostart_state.is_enabled());
        let mut view = SettingsCenterViewState {
            nav: desired_nav,
            voice_key_short: format_voice_key_short(&self.config.agent.voice_key),
            voice_mode_tap: self.is_voice_tap_mode(),
            capturing_voice_key: self.capturing_voice_key,
            ball_hidden: self.ball_hidden,
            autostart_state,
            autostart_error: None,
            nine_grid_open: self.nine_grid_state.is_some(),
            edge_cfg: self.config.edge_gesture.clone(),
            theme_preset: self.config.theme.preset.clone(),
            panel_alpha: self.config.theme.panel_alpha,
            ball_diameter: self.config.ball_diameter,
            global_radial_items: self.config.radial.items.clone(),
            radial_text_direction: self.config.radial.normalized_text_direction(),
            t9_default_en: t9_en,
            t9_flick_num: self.config.nine_grid.flick_up_number,
            trackpad: self.config.trackpad.clone(),
            ..SettingsCenterViewState::default()
        };
        view.clamp_for_config(&self.config.smart_context);
        view.ensure_nav_visible(&self.config.smart_context);
        self.last_settings_nav = view.nav;

        let layout =
            SettingsUiLayout::compute(self.screen_w, self.screen_h, &self.config.smart_context, &view);
        let sw = layout.width.round() as u32;
        let sh = layout.height.round() as u32;
        let default_x = ((self.screen_w as i32 - sw as i32) / 2).max(6);
        let default_y = ((self.screen_h as i32 - sh as i32) / 2).max(6);
        let (sx, sy) = match (self.persist.settings_x, self.persist.settings_y) {
            (Some(px), Some(py)) => self.clamp_rect_pos(px, py, sw as i32, sh as i32),
            _ => self.clamp_rect_pos(default_x, default_y, sw as i32, sh as i32),
        };
        let Some(win) = self.create_overlay_window(
            SurfaceRole::Settings,
            "gesturegear-settings",
            qh,
            sx,
            sy,
            sw,
            sh,
        ) else {
            return;
        };
        self.settings_state = Some(SettingsState {
            window: win,
            layout,
            view,
            saved_flash_until: None,
            scroll_acc: 0.0,
            touches: HashMap::new(),
            header_grab: None,
        });
    }

    fn close_settings_window(&mut self) {
        if self.capturing_voice_key {
            self.set_voice_key_capture(false);
        }
        let was_editing = self.is_settings_editing();
        if let Some(st) = &self.settings_state {
            self.last_settings_nav = st.view.nav;
        }
        self.settings_state = None;
        #[cfg(target_os = "macos")]
        self.prune_orphaned_mac_direct_touches();
        if was_editing {
            self.close_config_text_keyboard();
            self.recheck_secure_input_after_internal_edit(None);
        }
    }

    fn recompute_settings_layout(&mut self) {
        self.sync_settings_view_meta();
        if let Some(st) = &mut self.settings_state {
            st.view.clamp_for_config(&self.config.smart_context);
            self.last_settings_nav = st.view.nav;
            st.layout = SettingsUiLayout::compute(
                self.screen_w,
                self.screen_h,
                &self.config.smart_context,
                &st.view,
            );
            st.window.needs_redraw = true;
        }
    }

    fn flash_settings_saved(&mut self) {
        if let Some(st) = &mut self.settings_state {
            st.saved_flash_until = Some(Instant::now() + SAVED_FLASH);
            st.window.needs_redraw = true;
        }
    }

    fn read_clipboard_plain_text() -> String {
        #[cfg(target_os = "macos")]
        {
            let mut buf = vec![0u8; 2048];
            let len =
                unsafe { crate::macos::gg_macos_clipboard_get_utf8(buf.as_mut_ptr(), buf.len()) };
            if len == 0 {
                return String::new();
            }
            String::from_utf8_lossy(&buf[..len.min(buf.len())])
                .replace(['\r', '\n'], " ")
                .trim()
                .chars()
                .take(180)
                .collect()
        }
        #[cfg(not(target_os = "macos"))]
        {
            std::process::Command::new("wl-paste")
                .arg("-n")
                .output()
                .ok()
                .filter(|o| o.status.success())
                .map(|o| {
                    String::from_utf8_lossy(&o.stdout)
                        .replace(['\r', '\n'], " ")
                        .trim()
                        .chars()
                        .take(180)
                        .collect()
                })
                .unwrap_or_default()
        }
    }

    fn read_settings_field_value(&self, nav: SettingsNavTarget, sel_idx: usize, field: SettingsEditField) -> String {
        if nav == SettingsNavTarget::TrackpadShortcuts {
            let Some(item) = self.config.trackpad.shortcuts.get(sel_idx) else {
                return String::new();
            };
            return match field {
                SettingsEditField::ItemLabel => item.label.clone(),
                SettingsEditField::ItemAction => item.action.clone(),
                _ => String::new(),
            };
        }
        match field {
            SettingsEditField::ItemLabel => {
                if nav == SettingsNavTarget::GlobalRing {
                    self.config
                        .radial
                        .items
                        .get(sel_idx)
                        .map(|i| i.label.clone())
                        .unwrap_or_default()
                } else {
                    crate::render::settings_active_items_for_nav(&self.config.smart_context, nav)
                        .get(sel_idx)
                        .map(|i| i.label.clone())
                        .unwrap_or_default()
                }
            }
            SettingsEditField::ItemAction => {
                if nav == SettingsNavTarget::GlobalRing {
                    self.config
                        .radial
                        .items
                        .get(sel_idx)
                        .map(|i| i.action.clone())
                        .unwrap_or_default()
                } else {
                    crate::render::settings_active_items_for_nav(&self.config.smart_context, nav)
                        .get(sel_idx)
                        .map(|i| i.action.clone())
                        .unwrap_or_default()
                }
            }
            SettingsEditField::AppSceneName => match nav {
                SettingsNavTarget::AppScene(idx) => self
                    .config
                    .smart_context
                    .app_scenes
                    .get(idx)
                    .map(|a| a.name.clone())
                    .unwrap_or_default(),
                _ => String::new(),
            },
            SettingsEditField::AppSceneMatch => match nav {
                SettingsNavTarget::AppScene(idx) => self
                    .config
                    .smart_context
                    .app_scenes
                    .get(idx)
                    .map(|a| a.app_match.clone())
                    .unwrap_or_default(),
                _ => String::new(),
            },
        }
    }

    fn mutate_nav_scene_items<F>(&mut self, nav: SettingsNavTarget, f: F) -> bool
    where
        F: FnOnce(&mut Vec<ContextActionItemConfig>) -> bool,
    {
        match nav {
            SettingsNavTarget::General
            | SettingsNavTarget::InputDeck
            | SettingsNavTarget::EdgeGestures
            | SettingsNavTarget::Updates => false,
            SettingsNavTarget::TrackpadShortcuts => {
                let changed = f(&mut self.config.trackpad.shortcuts);
                if changed {
                    // 添加动作后选中并滚动到新行时，需要使用最新的列表长度。
                    if let Some(st) = &mut self.settings_state {
                        st.view
                            .trackpad
                            .shortcuts
                            .clone_from(&self.config.trackpad.shortcuts);
                    }
                }
                changed
            }
            SettingsNavTarget::GlobalRing => {
                let mut list: Vec<ContextActionItemConfig> = self
                    .config
                    .radial
                    .items
                    .iter()
                    .map(|it| ContextActionItemConfig::new(&it.label, &it.action, "normal"))
                    .collect();
                if f(&mut list) {
                    self.config.radial.items = list
                        .into_iter()
                        .map(|it| RadialItemConfig {
                            label: it.label,
                            action: it.action,
                        })
                        .collect();
                    true
                } else {
                    false
                }
            }
            SettingsNavTarget::BuiltinScene(idx) => {
                let sc = ALL_CONTEXT_SCENES[idx.min(ALL_CONTEXT_SCENES.len() - 1)];
                let mut list = resolved_builtin_scene_items(&self.config.smart_context, sc);
                if f(&mut list) {
                    let key = sc.config_key().to_string();
                    self.config.smart_context.scenes.remove(&key);
                    self.config.smart_context.scene_items.insert(key, list);
                    true
                } else {
                    false
                }
            }
            SettingsNavTarget::AppScene(idx) => {
                let Some(app_sc) = self.config.smart_context.app_scenes.get_mut(idx) else {
                    return false;
                };
                f(&mut app_sc.items)
            }
        }
    }

    fn write_settings_field_value(
        &mut self,
        nav: SettingsNavTarget,
        sel_idx: usize,
        field: SettingsEditField,
        new_val: String,
    ) -> bool {
        match field {
            SettingsEditField::ItemLabel => self.mutate_nav_scene_items(nav, |list| {
                if let Some(it) = list.get_mut(sel_idx) {
                    if it.label != new_val {
                        it.label = new_val;
                        return true;
                    }
                }
                false
            }),
            SettingsEditField::ItemAction => self.mutate_nav_scene_items(nav, |list| {
                if let Some(it) = list.get_mut(sel_idx) {
                    if it.action != new_val {
                        it.action = new_val;
                        return true;
                    }
                }
                false
            }),
            SettingsEditField::AppSceneName => {
                if let SettingsNavTarget::AppScene(idx) = nav {
                    if let Some(app_sc) = self.config.smart_context.app_scenes.get_mut(idx) {
                        if app_sc.name != new_val {
                            app_sc.name = new_val;
                            return true;
                        }
                    }
                }
                false
            }
            SettingsEditField::AppSceneMatch => {
                if let SettingsNavTarget::AppScene(idx) = nav {
                    if let Some(app_sc) = self.config.smart_context.app_scenes.get_mut(idx) {
                        if app_sc.app_match != new_val {
                            app_sc.app_match = new_val;
                            return true;
                        }
                    }
                }
                false
            }
        }
    }

    fn start_settings_field_edit(
        &mut self,
        field: SettingsEditField,
        override_val: Option<String>,
        conn: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        let Some((nav, sel_idx)) = self
            .settings_state
            .as_ref()
            .map(|st| (st.view.nav, st.view.selected_item_idx))
        else {
            return;
        };
        let buf = override_val.unwrap_or_else(|| self.read_settings_field_value(nav, sel_idx, field));
        if let Some(st) = &mut self.settings_state {
            st.view.editing = Some((field, buf));
        }
        self.recompute_settings_layout();
        self.open_config_text_keyboard(qh);

        // 若弹出底部辅助键盘会遮挡设置中心底部输入区，自动将设置窗口轻移到上方可见区
        if let (Some(kb_y), Some(st)) = (
            self.keyboard_state.as_ref().map(|k| k.window.pos.target_y),
            self.settings_state.as_mut(),
        ) {
            let sh = st.layout.height.round() as i32;
            if st.window.pos.target_y + sh > kb_y - 6 {
                let ny = (kb_y - sh - 6).max(6);
                let nx = st.window.pos.target_x;
                st.window.request_move(nx, ny, conn, qh);
            }
        }
    }

    fn finish_settings_text_edit(&mut self) {
        if let Some(st) = &mut self.settings_state {
            st.view.editing = None;
        }
        self.close_config_text_keyboard();
        self.recompute_settings_layout();
        self.recheck_secure_input_after_internal_edit(None);
    }

    fn apply_settings_text_op(&mut self, op: TextOp, qh: &QueueHandle<Self>) {
        let Some((nav, sel_idx, field, mut buf)) = self.settings_state.as_ref().and_then(|st| {
            let (f, b) = st.view.editing.as_ref()?;
            Some((st.view.nav, st.view.selected_item_idx, *f, b.clone()))
        }) else {
            return;
        };

        let mut finish = false;
        match op {
            TextOp::Push(s) => {
                buf.push_str(&s);
            }
            TextOp::Backspace => {
                buf.pop();
            }
            TextOp::Finish => {
                finish = true;
            }
        }

        if let Some(st) = &mut self.settings_state {
            if finish {
                st.view.editing = None;
            } else {
                st.view.editing = Some((field, buf.clone()));
            }
            st.window.needs_redraw = true;
        }

        let mutated = self.write_settings_field_value(nav, sel_idx, field, buf);
        if mutated {
            self.save_config_file();
            self.flash_settings_saved();
            if nav == SettingsNavTarget::TrackpadShortcuts {
                self.refresh_trackpad_zones(qh);
            } else {
                self.reevaluate_cached_context(qh);
            }
        }
        if finish {
            self.close_config_text_keyboard();
            self.recheck_secure_input_after_internal_edit(Some(qh));
        }
        self.recompute_settings_layout();
    }

    pub fn reset_all_positions(&mut self, conn: &Connection, qh: &QueueHandle<Self>) {
        self.close_radial_menu();
        let panels_open = Some(self.has_any_open_panel());
        let last_mode = self.persist.last_mode;
        let last_layout = self.persist.last_layout.clone();
        let last_panels = self.persist.last_panels.clone();
        let profile_idx = self.persist.agent_profile_idx;
        self.persist = PersistentState {
            panels_open,
            last_mode,
            last_layout,
            last_panels,
            agent_profile_idx: profile_idx,
            ..PersistentState::default()
        };
        self.persist.save();

        let bsize = self.ball_surface_size();
        let default_x = (self.screen_w as i32 - bsize as i32 - 200).max(8);
        let default_y = ((self.screen_h as i32) * 2 / 5)
            .clamp(40, (self.screen_h as i32 - bsize as i32 - 12).max(40));
        let (bx, by) = self.clamp_ball_pos(default_x, default_y);
        if let Some(bw) = &mut self.ball_win {
            bw.request_move(bx, by, conn, qh);
            bw.needs_redraw = true;
        }
        self.retile_current_layout(qh);
        self.reposition_context_bar_for_ball(bx, by, qh);
        if let Some(st) = &mut self.settings_state {
            let sw = st.layout.width.round() as i32;
            let sh = st.layout.height.round() as i32;
            let dx = ((self.screen_w as i32 - sw) / 2).max(6);
            let dy = ((self.screen_h as i32 - sh) / 2).max(6);
            st.window.request_move(dx, dy, conn, qh);
            st.window.needs_redraw = true;
        }
    }

    fn on_settings_touch_down(&mut self, id: i32, lx: f64, ly: f64) {
        self.touch_activity();
        let has_active_item = self
            .settings_state
            .as_ref()
            .map(|st| !settings_active_items_for_view(&self.config.smart_context, &st.view).is_empty())
            .unwrap_or(false);
        let upd_status = self.updater.status();
        if let Some(st) = &mut self.settings_state {
            let mut hit = st
                .layout
                .hit_test(lx, ly, &st.view, has_active_item, &upd_status);
            if matches!(hit, SettingsHit::TransparencySlider(_) | SettingsHit::ResetTransparency)
                && st.transparency_preview().is_some()
            {
                return;
            }
            if hit == SettingsHit::HeaderDrag {
                if st.header_grab.is_some() {
                    hit = SettingsHit::Background;
                } else {
                    st.header_grab = Some((st.window.pos.active_x, st.window.pos.active_y, lx, ly));
                }
            }
            st.touches.insert(
                id,
                SettingsTouchPoint {
                    hit,
                    start_lx: lx,
                    start_ly: ly,
                    max_move: 0.0,
                },
            );
            st.window.needs_redraw = true;
        }
    }

    fn on_settings_touch_motion(
        &mut self,
        id: i32,
        lx: f64,
        ly: f64,
        conn: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        let Some(st) = &mut self.settings_state else {
            return;
        };
        let Some(pt) = st.touches.get_mut(&id) else {
            return;
        };
        if let SettingsHit::TransparencySlider(percent) = &mut pt.hit {
            let next = st.layout.transparency_at(lx);
            if *percent != next {
                *percent = next;
                st.window.needs_redraw = true;
            }
            return;
        }
        let dist = ((lx - pt.start_lx).powi(2) + (ly - pt.start_ly).powi(2)).sqrt();
        if dist > pt.max_move {
            pt.max_move = dist;
        }
        if pt.hit != SettingsHit::HeaderDrag {
            return;
        }
        let Some((orig_x, orig_y, ox, oy)) = st.header_grab else {
            return;
        };
        let (base_x, base_y) = if Self::touch_latches_surface_origin(id >= 0) {
            (orig_x, orig_y)
        } else {
            (st.window.pos.active_x, st.window.pos.active_y)
        };
        let nx = (base_x as f64 + lx - ox).round() as i32;
        let ny = (base_y as f64 + ly - oy).round() as i32;
        let sw = st.layout.width.round() as i32;
        let sh = st.layout.height.round() as i32;
        let max_x = (self.screen_w as i32 - sw - 6).max(6);
        let max_y = (self.screen_h as i32 - sh - 6).max(6);
        let cx = nx.clamp(6, max_x);
        let cy = ny.clamp(6, max_y);
        st.window.request_move(cx, cy, conn, qh);
    }

    fn on_settings_touch_up(
        &mut self,
        id: i32,
        release_gx: Option<f64>,
        conn: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        self.touch_activity();
        let mut hit_to_apply: Option<SettingsHit> = None;
        let mut save_pos: Option<(i32, i32)> = None;
        let mut close = false;
        let mut open_agent_config = false;

        if let Some(st) = &mut self.settings_state {
            let Some(pt) = st.touches.remove(&id) else {
                return;
            };
            if pt.hit == SettingsHit::HeaderDrag {
                st.header_grab = None;
                save_pos = Some((st.window.pos.target_x, st.window.pos.target_y));
            } else if let SettingsHit::TransparencySlider(preview) = pt.hit {
                // AppKit 可能合并最后一次移动。Wayland 的松手事件没有坐标，沿用预览值。
                let percent = release_gx.map_or(preview, |gx| {
                    st.layout.transparency_at(gx - f64::from(st.window.pos.active_x))
                });
                hit_to_apply = Some(SettingsHit::TransparencySlider(percent));
            } else if pt.max_move < 20.0 {
                match pt.hit {
                    SettingsHit::CloseBtn => close = true,
                    SettingsHit::OpenAgentConfig => open_agent_config = true,
                    SettingsHit::QuitApp => {
                        self.running = false;
                        return;
                    }
                    other => hit_to_apply = Some(other),
                }
            }
        }

        if let Some((sx, sy)) = save_pos {
            self.persist.settings_x = Some(sx);
            self.persist.settings_y = Some(sy);
            self.persist.save();
        }

        if let Some(hit) = hit_to_apply {
            // 切换导航或点击非编辑控件时自动收起正在编辑的字段状态
            let keeps_editing = matches!(
                hit,
                SettingsHit::EditField(_)
                    | SettingsHit::PasteField(_)
                    | SettingsHit::ApplyActionTemplate(_)
                    | SettingsHit::ClearEditingField
                    | SettingsHit::Background
            );
            if !keeps_editing && self.is_settings_editing() {
                self.finish_settings_text_edit();
            }

            let cur_nav = self
                .settings_state
                .as_ref()
                .map(|st| st.view.nav)
                .unwrap_or(SettingsNavTarget::General);
            let cur_sel = self
                .settings_state
                .as_ref()
                .map(|st| st.view.selected_item_idx)
                .unwrap_or(0);

            let mut config_changed = false;
            let mut context_changed = false;

            match hit {
                SettingsHit::SelectNav(target) => {
                    if matches!(target, SettingsNavTarget::AppScene(_))
                        && self.config.smart_context.app_scenes.is_empty()
                    {
                        let snap = &self.context_engine.last_snapshot;
                        let (init_name, init_match) =
                            if !snap.is_finder && !snap.app_name.trim().is_empty() {
                                let m = if !snap.bundle_id.trim().is_empty() {
                                    snap.bundle_id.clone()
                                } else {
                                    snap.app_name.clone()
                                };
                                (snap.app_name.clone(), m)
                            } else {
                                ("自定义应用 1".into(), String::new())
                            };
                        self.config
                            .smart_context
                            .app_scenes
                            .push(CustomAppSceneConfig {
                                name: init_name,
                                app_match: init_match,
                                ..CustomAppSceneConfig::default()
                            });
                        config_changed = true;
                        context_changed = true;
                    }
                    if let Some(st) = &mut self.settings_state {
                        if let SettingsNavTarget::BuiltinScene(idx) = target {
                            if idx < 7 {
                                st.view.last_finder_scene_idx = idx;
                            }
                        }
                        st.view.nav = target;
                        st.view.selected_item_idx = 0;
                        st.view.active_scroll = 0;
                        st.view.lib_scroll = 0;
                        st.view.notes_scroll = 0;
                        st.view.right_tab = SettingsRightTab::Library;
                    }
                }
                SettingsHit::SelectThemePreset(p_idx) => {
                    if let Some(&(preset_key, _)) = THEME_PRESETS.get(p_idx) {
                        if !self.config.theme.preset.eq_ignore_ascii_case(preset_key) {
                            self.config.theme.preset = preset_key.to_string();
                            self.refresh_theme_palette();
                            config_changed = true;
                        }
                    }
                }
                SettingsHit::TransparencySlider(percent) => {
                    config_changed = self.config.theme.global_transparency_percent != percent;
                    self.config.theme.global_transparency_percent = percent;
                }
                SettingsHit::ResetTransparency => {
                    config_changed = self.config.theme.global_transparency_percent != 0;
                    self.config.theme.global_transparency_percent = 0;
                }
                SettingsHit::PanelAlphaOut => {
                    let next = (self.config.theme.panel_alpha - 0.05).clamp(0.55, 1.0);
                    if (next - self.config.theme.panel_alpha).abs() > 0.004 {
                        self.config.theme.panel_alpha = (next * 100.0).round() / 100.0;
                        self.refresh_theme_palette();
                        config_changed = true;
                    }
                }
                SettingsHit::PanelAlphaIn => {
                    let next = (self.config.theme.panel_alpha + 0.05).clamp(0.55, 1.0);
                    if (next - self.config.theme.panel_alpha).abs() > 0.004 {
                        self.config.theme.panel_alpha = (next * 100.0).round() / 100.0;
                        self.refresh_theme_palette();
                        config_changed = true;
                    }
                }
                SettingsHit::BallSizeOut => {
                    let next = self.config.ball_diameter.saturating_sub(4).clamp(38, 84);
                    if next != self.config.ball_diameter {
                        self.config.ball_diameter = next;
                        self.resize_ball_window(qh);
                        config_changed = true;
                    }
                }
                SettingsHit::BallSizeIn => {
                    let next = (self.config.ball_diameter + 4).clamp(38, 84);
                    if next != self.config.ball_diameter {
                        self.config.ball_diameter = next;
                        self.resize_ball_window(qh);
                        config_changed = true;
                    }
                }
                SettingsHit::TriggerCalm => {
                    if self.config.smart_context.normalized_trigger_mode() != "calm"
                        || !self.config.smart_context.enabled
                    {
                        self.config.smart_context.enabled = true;
                        self.config.smart_context.trigger_mode = "calm".into();
                        self.quick_ring_open = false;
                        self.context_engine.manual_collapsed = false;
                        config_changed = true;
                        context_changed = true;
                    }
                }
                SettingsHit::TriggerPill => {
                    if self.config.smart_context.normalized_trigger_mode() != "pill"
                        || !self.config.smart_context.enabled
                    {
                        self.config.smart_context.enabled = true;
                        self.config.smart_context.trigger_mode = "pill".into();
                        self.quick_ring_open = false;
                        self.context_engine.manual_collapsed = false;
                        config_changed = true;
                        context_changed = true;
                    }
                }
                SettingsHit::TriggerAuto => {
                    if self.config.smart_context.normalized_trigger_mode() != "auto"
                        || !self.config.smart_context.enabled
                    {
                        self.config.smart_context.enabled = true;
                        self.config.smart_context.trigger_mode = "auto".into();
                        self.quick_ring_open = false;
                        self.context_engine.manual_collapsed = false;
                        config_changed = true;
                        context_changed = true;
                    }
                }
                SettingsHit::RadialTextHorizontal
                | SettingsHit::RadialTextRadial
                | SettingsHit::RadialTextTangent => {
                    let desired = match hit {
                        SettingsHit::RadialTextRadial => RadialTextDirection::Radial,
                        SettingsHit::RadialTextTangent => RadialTextDirection::Tangent,
                        _ => RadialTextDirection::Horizontal,
                    };
                    if self.config.radial.normalized_text_direction() != desired {
                        self.config.radial.text_direction = desired.as_config_str().into();
                        if let Some(cb) = &mut self.context_bar_state {
                            cb.window.needs_redraw = true;
                        }
                        if let Some(rs) = &mut self.radial_state {
                            rs.window.needs_redraw = true;
                        }
                        config_changed = true;
                    }
                }
                SettingsHit::T9LangZh => {
                    if !self
                        .config
                        .nine_grid
                        .default_sub_mode
                        .eq_ignore_ascii_case("zh")
                    {
                        self.config.nine_grid.default_sub_mode = "zh".into();
                        if let Some(eng) = &mut self.t9_engine {
                            eng.clear_composition();
                            eng.sub_mode = T9SubMode::ZhT9;
                            eng.primary_lang = T9SubMode::ZhT9;
                        }
                        self.refresh_nine_grid_layout();
                        config_changed = true;
                    }
                }
                SettingsHit::T9LangEn => {
                    if !self
                        .config
                        .nine_grid
                        .default_sub_mode
                        .eq_ignore_ascii_case("en")
                    {
                        self.config.nine_grid.default_sub_mode = "en".into();
                        if let Some(eng) = &mut self.t9_engine {
                            eng.clear_composition();
                            eng.sub_mode = T9SubMode::EnT9;
                            eng.primary_lang = T9SubMode::EnT9;
                        }
                        self.refresh_nine_grid_layout();
                        config_changed = true;
                    }
                }
                SettingsHit::ToggleT9FlickNumber => {
                    self.config.nine_grid.flick_up_number = !self.config.nine_grid.flick_up_number;
                    if let Some(ng) = &mut self.nine_grid_state {
                        ng.window.needs_redraw = true;
                    }
                    config_changed = true;
                }
                SettingsHit::TrackpadSensOut => {
                    let next = (self.config.trackpad.sensitivity - 0.2).clamp(0.6, 4.0);
                    if (next - self.config.trackpad.sensitivity).abs() > 0.01 {
                        self.config.trackpad.sensitivity = (next * 10.0).round() / 10.0;
                        config_changed = true;
                    }
                }
                SettingsHit::TrackpadSensIn => {
                    let next = (self.config.trackpad.sensitivity + 0.2).clamp(0.6, 4.0);
                    if (next - self.config.trackpad.sensitivity).abs() > 0.01 {
                        self.config.trackpad.sensitivity = (next * 10.0).round() / 10.0;
                        config_changed = true;
                    }
                }
                SettingsHit::ToggleTrackpadNaturalScroll => {
                    self.config.trackpad.natural_scroll = !self.config.trackpad.natural_scroll;
                    config_changed = true;
                }
                SettingsHit::ToggleTrackpadVoiceBtn => {
                    self.config.trackpad.show_voice_button =
                        !self.config.trackpad.show_voice_button;
                    if !self.config.trackpad.show_voice_button {
                        self.release_trackpad_voice(Some(conn));
                    }
                    self.refresh_trackpad_zones(qh);
                    config_changed = true;
                }
                SettingsHit::TrackpadLocatorBeaconAndHalo
                | SettingsHit::TrackpadLocatorBeaconOnly
                | SettingsHit::TrackpadLocatorOff => {
                    let target_mode = match hit {
                        SettingsHit::TrackpadLocatorBeaconOnly => {
                            TrackpadCursorLocatorMode::BeaconOnly
                        }
                        SettingsHit::TrackpadLocatorOff => TrackpadCursorLocatorMode::Off,
                        _ => TrackpadCursorLocatorMode::BeaconAndHalo,
                    };
                    if self.config.trackpad.locator_mode() != target_mode {
                        self.config.trackpad.cursor_locator = target_mode.as_config_str().into();
                        if target_mode == TrackpadCursorLocatorMode::Off {
                            self.close_cursor_beacon();
                        } else if self.trackpad_state.is_some() {
                            self.sync_cursor_beacon_overlay(
                                Instant::now(),
                                target_mode.has_beacon(),
                                true,
                                qh,
                            );
                        }
                        config_changed = true;
                    }
                }
                SettingsHit::NavScrollPrev => {
                    if let Some(st) = &mut self.settings_state {
                        st.view.nav_scroll = st.view.nav_scroll.saturating_sub(1);
                    }
                }
                SettingsHit::NavScrollNext => {
                    if let Some(st) = &mut self.settings_state {
                        st.view.nav_scroll += 1;
                    }
                }
                SettingsHit::AddAppScene => {
                    let snap = &self.context_engine.last_snapshot;
                    let (init_name, init_match) =
                        if !snap.is_finder && !snap.app_name.trim().is_empty() {
                            let m = if !snap.bundle_id.trim().is_empty() {
                                snap.bundle_id.clone()
                            } else {
                                snap.app_name.clone()
                            };
                            (snap.app_name.clone(), m)
                        } else {
                            (
                                format!(
                                    "自定义应用 {}",
                                    self.config.smart_context.app_scenes.len() + 1
                                ),
                                String::new(),
                            )
                        };
                    let need_edit_match = init_match.is_empty();
                    let new_scene = CustomAppSceneConfig {
                        name: init_name,
                        app_match: init_match,
                        ..CustomAppSceneConfig::default()
                    };
                    self.config.smart_context.app_scenes.push(new_scene);
                    let new_idx = self.config.smart_context.app_scenes.len() - 1;
                    if let Some(st) = &mut self.settings_state {
                        st.view.nav = SettingsNavTarget::AppScene(new_idx);
                        st.view.selected_item_idx = 0;
                        st.view.active_scroll = 0;
                        st.view.lib_scroll = 0;
                        st.view.right_tab = SettingsRightTab::Library;
                        st.view.ensure_nav_visible(&self.config.smart_context);
                    }
                    config_changed = true;
                    context_changed = true;
                    if need_edit_match {
                        self.start_settings_field_edit(
                            SettingsEditField::AppSceneMatch,
                            None,
                            conn,
                            qh,
                        );
                    }
                }
                SettingsHit::ToggleMousePanel => {
                    self.toggle_panel_in_layout(ModeId::Mouse, qh);
                }
                SettingsHit::ToggleNineGridPanel => {
                    if cur_nav == SettingsNavTarget::InputDeck {
                        if self.is_panel_open(ModeId::NineGrid) {
                            self.close_single_panel(ModeId::NineGrid, qh);
                        } else {
                            self.switch_input_deck_mode(ModeId::NineGrid, qh);
                        }
                    } else {
                        self.toggle_panel_in_layout(ModeId::NineGrid, qh);
                    }
                }
                SettingsHit::ToggleKeyboardPanel => {
                    if cur_nav == SettingsNavTarget::InputDeck {
                        if self.is_panel_open(ModeId::Keyboard) {
                            self.close_single_panel(ModeId::Keyboard, qh);
                        } else {
                            self.switch_input_deck_mode(ModeId::Keyboard, qh);
                        }
                    } else {
                        self.toggle_panel_in_layout(ModeId::Keyboard, qh);
                    }
                }
                SettingsHit::ToggleAgentPanel => {
                    if cur_nav == SettingsNavTarget::InputDeck {
                        if self.is_panel_open(ModeId::Agent) {
                            self.close_single_panel(ModeId::Agent, qh);
                        } else {
                            self.switch_input_deck_mode(ModeId::Agent, qh);
                        }
                    } else {
                        self.toggle_panel_in_layout(ModeId::Agent, qh);
                    }
                }
                SettingsHit::RetileLayout => {
                    self.retile_current_layout(qh);
                }
                SettingsHit::AutostartOn => {
                    self.apply_autostart_enabled(true);
                }
                SettingsHit::AutostartOff => {
                    self.apply_autostart_enabled(false);
                }
                SettingsHit::RestoreOn => {
                    if !self.config.restore_last_mode {
                        self.config.restore_last_mode = true;
                        config_changed = true;
                    }
                }
                SettingsHit::RestoreOff => {
                    if self.config.restore_last_mode {
                        self.config.restore_last_mode = false;
                        config_changed = true;
                    }
                }
                SettingsHit::TapRing => {
                    if !self.config.ball_tap_mode.eq_ignore_ascii_case("ring") {
                        self.config.ball_tap_mode = "ring".into();
                        config_changed = true;
                    }
                }
                SettingsHit::TapLast => {
                    if !self.config.ball_tap_mode.eq_ignore_ascii_case("last") {
                        self.config.ball_tap_mode = "last".into();
                        self.quick_ring_open = false;
                        self.sync_context_ui(qh);
                        config_changed = true;
                    }
                }
                SettingsHit::TapCycle => {
                    if !self.config.ball_tap_mode.eq_ignore_ascii_case("cycle") {
                        self.config.ball_tap_mode = "cycle".into();
                        self.quick_ring_open = false;
                        self.sync_context_ui(qh);
                        config_changed = true;
                    }
                }
                SettingsHit::ToggleSmartContext => {
                    self.config.smart_context.enabled = !self.config.smart_context.enabled;
                    if !self.config.smart_context.enabled {
                        #[cfg(target_os = "macos")]
                        unsafe {
                            crate::macos::gg_macos_set_finder_multiselect(false);
                        }
                    }
                    config_changed = true;
                    self.refresh_platform_context(qh);
                }
                SettingsHit::SmartContextPosBall => {
                    if !self
                        .config
                        .smart_context
                        .position_mode
                        .eq_ignore_ascii_case("ball")
                    {
                        self.config.smart_context.position_mode = "ball".into();
                        config_changed = true;
                        self.sync_context_ui(qh);
                    }
                }
                SettingsHit::SmartContextPosCursor => {
                    if !self
                        .config
                        .smart_context
                        .position_mode
                        .eq_ignore_ascii_case("cursor")
                    {
                        self.config.smart_context.position_mode = "cursor".into();
                        config_changed = true;
                        self.sync_context_ui(qh);
                    }
                }
                SettingsHit::ContextScaleOut => {
                    let next = (self.config.smart_context.scale - 0.10).clamp(0.75, 1.50);
                    if (next - self.config.smart_context.scale).abs() > 0.005 {
                        self.config.smart_context.scale = (next * 100.0).round() / 100.0;
                        config_changed = true;
                        self.sync_context_ui(qh);
                    }
                }
                SettingsHit::ContextScaleReset => {
                    if (self.config.smart_context.scale - 1.0).abs() > 0.005 {
                        self.config.smart_context.scale = 1.0;
                        config_changed = true;
                        self.sync_context_ui(qh);
                    }
                }
                SettingsHit::ContextScaleIn => {
                    let next = (self.config.smart_context.scale + 0.10).clamp(0.75, 1.50);
                    if (next - self.config.smart_context.scale).abs() > 0.005 {
                        self.config.smart_context.scale = (next * 100.0).round() / 100.0;
                        config_changed = true;
                        self.sync_context_ui(qh);
                    }
                }
                SettingsHit::VoiceModeHold => {
                    if self.is_voice_tap_mode() {
                        self.cancel_voice_tap_recording_if_active(Some(conn));
                        self.config.agent.voice_mode = "hold".into();
                        self.refresh_agent_layout();
                        config_changed = true;
                        context_changed = true;
                    }
                }
                SettingsHit::VoiceModeTap => {
                    if !self.is_voice_tap_mode() {
                        self.config.agent.voice_mode = "tap".into();
                        self.refresh_agent_layout();
                        config_changed = true;
                        context_changed = true;
                    }
                }
                SettingsHit::VoiceCyclePreset => {
                    self.set_voice_key_capture(false);
                    let cur = self.config.agent.voice_key.trim().to_ascii_uppercase();
                    let next_idx = VOICE_KEY_PRESETS
                        .iter()
                        .position(|(k, _)| cur == *k)
                        .map(|i| (i + 1) % VOICE_KEY_PRESETS.len())
                        .unwrap_or(0);
                    self.config.agent.voice_key = VOICE_KEY_PRESETS[next_idx].0.to_string();
                    self.refresh_agent_layout();
                    config_changed = true;
                }
                SettingsHit::VoiceToggleCapture => {
                    let next = !self.capturing_voice_key;
                    self.set_voice_key_capture(next);
                }
                SettingsHit::ToggleHideBall => {
                    let next = !self.ball_hidden;
                    self.set_ball_hidden(next, Some(conn), qh);
                }
                SettingsHit::ResetAllPositions => {
                    self.reset_all_positions(conn, qh);
                }
                SettingsHit::EdgeToggleEnabled => {
                    self.config.edge_gesture.enabled = !self.config.edge_gesture.enabled;
                    self.sync_edge_gesture_runtime(qh);
                    config_changed = true;
                }
                SettingsHit::EdgeShowBarAlways => {
                    if !self.config.edge_gesture.show_home_bar {
                        self.config.edge_gesture.show_home_bar = true;
                        self.sync_edge_gesture_runtime(qh);
                        config_changed = true;
                    }
                }
                SettingsHit::EdgeShowBarSwipeOnly => {
                    if self.config.edge_gesture.show_home_bar {
                        self.config.edge_gesture.show_home_bar = false;
                        self.sync_edge_gesture_runtime(qh);
                        config_changed = true;
                    }
                }
                SettingsHit::EdgeToggleBottom => {
                    self.config.edge_gesture.bottom_enabled =
                        !self.config.edge_gesture.bottom_enabled;
                    self.sync_edge_gesture_runtime(qh);
                    config_changed = true;
                }
                SettingsHit::EdgeUpMissionControl => {
                    self.config.edge_gesture.bottom_enabled = true;
                    self.config.edge_gesture.swipe_up_action = "mission_control".into();
                    self.sync_edge_gesture_runtime(qh);
                    config_changed = true;
                }
                SettingsHit::EdgeUpAppExpose => {
                    self.config.edge_gesture.bottom_enabled = true;
                    self.config.edge_gesture.swipe_up_action = "app_expose".into();
                    self.sync_edge_gesture_runtime(qh);
                    config_changed = true;
                }
                SettingsHit::EdgeUpShowDesktop => {
                    self.config.edge_gesture.bottom_enabled = true;
                    self.config.edge_gesture.swipe_up_action = "show_desktop".into();
                    self.sync_edge_gesture_runtime(qh);
                    config_changed = true;
                }
                SettingsHit::EdgeHoldAppExpose => {
                    self.config.edge_gesture.bottom_enabled = true;
                    self.config.edge_gesture.swipe_up_hold_action = "app_expose".into();
                    self.sync_edge_gesture_runtime(qh);
                    config_changed = true;
                }
                SettingsHit::EdgeHoldQuickRing => {
                    self.config.edge_gesture.bottom_enabled = true;
                    self.config.edge_gesture.swipe_up_hold_action = "quick_ring".into();
                    self.sync_edge_gesture_runtime(qh);
                    config_changed = true;
                }
                SettingsHit::EdgeHoldTogglePanels => {
                    self.config.edge_gesture.bottom_enabled = true;
                    self.config.edge_gesture.swipe_up_hold_action = "toggle_panels".into();
                    self.sync_edge_gesture_runtime(qh);
                    config_changed = true;
                }
                SettingsHit::EdgeHoldShowDesktop => {
                    self.config.edge_gesture.bottom_enabled = true;
                    self.config.edge_gesture.swipe_up_hold_action = "show_desktop".into();
                    self.sync_edge_gesture_runtime(qh);
                    config_changed = true;
                }
                SettingsHit::EdgeHorizSpace => {
                    self.config.edge_gesture.bottom_enabled = true;
                    self.config.edge_gesture.bottom_horiz_action = "switch_space".into();
                    self.sync_edge_gesture_runtime(qh);
                    config_changed = true;
                }
                SettingsHit::EdgeHorizApp => {
                    self.config.edge_gesture.bottom_enabled = true;
                    self.config.edge_gesture.bottom_horiz_action = "switch_app".into();
                    self.sync_edge_gesture_runtime(qh);
                    config_changed = true;
                }
                SettingsHit::EdgeHorizOff => {
                    self.config.edge_gesture.bottom_horiz_action = "none".into();
                    self.sync_edge_gesture_runtime(qh);
                    config_changed = true;
                }
                SettingsHit::EdgeScopeAll => {
                    self.config.edge_gesture.display_scope = "all".into();
                    self.sync_edge_gesture_runtime(qh);
                    config_changed = true;
                }
                SettingsHit::EdgeScopeExternal => {
                    self.config.edge_gesture.display_scope = "external".into();
                    self.sync_edge_gesture_runtime(qh);
                    config_changed = true;
                }
                SettingsHit::EdgeScopePrimary => {
                    self.config.edge_gesture.display_scope = "primary".into();
                    self.sync_edge_gesture_runtime(qh);
                    config_changed = true;
                }
                SettingsHit::EdgeInputAll => {
                    if self.config.edge_gesture.touch_only {
                        self.config.edge_gesture.touch_only = false;
                        self.sync_edge_gesture_runtime(qh);
                        config_changed = true;
                    }
                }
                SettingsHit::EdgeInputTouchOnly => {
                    if !self.config.edge_gesture.touch_only {
                        self.config.edge_gesture.touch_only = true;
                        self.sync_edge_gesture_runtime(qh);
                        config_changed = true;
                    }
                }
                SettingsHit::EdgeFsSingle => {
                    if self.config.edge_gesture.fullscreen_double_swipe {
                        self.config.edge_gesture.fullscreen_double_swipe = false;
                        self.sync_edge_gesture_runtime(qh);
                        config_changed = true;
                    }
                }
                SettingsHit::EdgeFsDouble => {
                    if !self.config.edge_gesture.fullscreen_double_swipe {
                        self.config.edge_gesture.fullscreen_double_swipe = true;
                        self.sync_edge_gesture_runtime(qh);
                        config_changed = true;
                    }
                }
                SettingsHit::AutoUpdateOn => {
                    if !self.config.auto_check_updates {
                        self.config.auto_check_updates = true;
                        self.updater.set_auto_check_enabled(true);
                        config_changed = true;
                    }
                }
                SettingsHit::AutoUpdateOff => {
                    if self.config.auto_check_updates {
                        self.config.auto_check_updates = false;
                        self.updater.set_auto_check_enabled(false);
                        config_changed = true;
                    }
                }
                SettingsHit::CheckUpdatesNow => {
                    if let Some(st) = &mut self.settings_state {
                        st.view.notes_scroll = 0;
                    }
                    self.updater.check_for_updates_async();
                }
                SettingsHit::StartOrRetryUpdate => {
                    self.updater.start_download_and_install();
                }
                SettingsHit::CancelUpdateDownload => {
                    self.updater.cancel_download();
                }
                SettingsHit::OpenReleasePage => {
                    self.updater.open_release_page();
                }
                SettingsHit::NotesScrollPrev => {
                    if let Some(st) = &mut self.settings_state {
                        st.view.notes_scroll = st.view.notes_scroll.saturating_sub(1);
                    }
                }
                SettingsHit::NotesScrollNext => {
                    if let Some(st) = &mut self.settings_state {
                        st.view.notes_scroll = st.view.notes_scroll.saturating_add(1);
                    }
                }
                SettingsHit::ToggleSceneEnabled => match cur_nav {
                    SettingsNavTarget::TrackpadShortcuts => {
                        self.config.trackpad.show_shortcut_bar =
                            !self.config.trackpad.show_shortcut_bar;
                        config_changed = true;
                    }
                    SettingsNavTarget::BuiltinScene(idx) => {
                        let sc = ALL_CONTEXT_SCENES[idx.min(ALL_CONTEXT_SCENES.len() - 1)];
                        let next = !is_builtin_scene_enabled(&self.config.smart_context, sc);
                        set_builtin_scene_enabled(&mut self.config.smart_context, sc, next);
                        config_changed = true;
                        context_changed = true;
                    }
                    SettingsNavTarget::AppScene(idx) => {
                        if let Some(app_sc) = self.config.smart_context.app_scenes.get_mut(idx) {
                            app_sc.enabled = !app_sc.enabled;
                            config_changed = true;
                            context_changed = true;
                        }
                    }
                    SettingsNavTarget::General
                    | SettingsNavTarget::GlobalRing
                    | SettingsNavTarget::InputDeck
                    | SettingsNavTarget::EdgeGestures
                    | SettingsNavTarget::Updates => {}
                },
                SettingsHit::ResetCurrentScene => {
                    if matches!(
                        cur_nav,
                        SettingsNavTarget::TrackpadShortcuts | SettingsNavTarget::GlobalRing
                    ) {
                        if cur_nav == SettingsNavTarget::TrackpadShortcuts {
                            self.config.trackpad.shortcuts =
                                crate::config::TrackpadConfig::default().shortcuts;
                        } else {
                            self.config.radial.items = crate::config::RadialConfig::default().items;
                            context_changed = true;
                        }
                        if let Some(st) = &mut self.settings_state {
                            st.view.selected_item_idx = 0;
                            st.view.active_scroll = 0;
                        }
                        config_changed = true;
                    } else if let SettingsNavTarget::BuiltinScene(idx) = cur_nav {
                        let sc = ALL_CONTEXT_SCENES[idx.min(ALL_CONTEXT_SCENES.len() - 1)];
                        let key = sc.config_key();
                        self.config.smart_context.scene_items.remove(key);
                        self.config.smart_context.scenes.remove(key);
                        set_builtin_scene_enabled(&mut self.config.smart_context, sc, true);
                        if let Some(st) = &mut self.settings_state {
                            st.view.selected_item_idx = 0;
                            st.view.active_scroll = 0;
                        }
                        config_changed = true;
                        context_changed = true;
                    }
                }
                SettingsHit::DeleteAppScene => {
                    if let SettingsNavTarget::AppScene(idx) = cur_nav {
                        if idx < self.config.smart_context.app_scenes.len() {
                            self.config.smart_context.app_scenes.remove(idx);
                            if let Some(st) = &mut self.settings_state {
                                st.view.nav = if self.config.smart_context.app_scenes.is_empty() {
                                    SettingsNavTarget::BuiltinScene(0)
                                } else {
                                    SettingsNavTarget::AppScene(
                                        idx.min(self.config.smart_context.app_scenes.len() - 1),
                                    )
                                };
                                st.view.selected_item_idx = 0;
                                st.view.active_scroll = 0;
                            }
                            config_changed = true;
                            context_changed = true;
                        }
                    }
                }
                SettingsHit::BindFrontmostApp => {
                    if let SettingsNavTarget::AppScene(idx) = cur_nav {
                        let snap = &self.context_engine.last_snapshot;
                        if let Some(app_sc) = self.config.smart_context.app_scenes.get_mut(idx) {
                            if !snap.app_name.trim().is_empty() {
                                app_sc.name = snap.app_name.clone();
                            }
                            if !snap.bundle_id.trim().is_empty() {
                                app_sc.app_match = snap.bundle_id.clone();
                            } else if !snap.app_name.trim().is_empty() {
                                app_sc.app_match = snap.app_name.clone();
                            }
                            config_changed = true;
                            context_changed = true;
                        }
                    }
                }
                SettingsHit::EditField(field) => {
                    self.start_settings_field_edit(field, None, conn, qh);
                }
                SettingsHit::PasteField(field) => {
                    let clip = Self::read_clipboard_plain_text();
                    if !clip.is_empty() {
                        if self.write_settings_field_value(cur_nav, cur_sel, field, clip.clone()) {
                            config_changed = true;
                            context_changed = true;
                        }
                        if let Some(st) = &mut self.settings_state {
                            if let Some((ef, buf)) = &mut st.view.editing {
                                if *ef == field {
                                    *buf = clip;
                                }
                            }
                        }
                    }
                }
                SettingsHit::ActiveScrollPrev => {
                    if let Some(st) = &mut self.settings_state {
                        st.view.active_scroll = st.view.active_scroll.saturating_sub(1);
                    }
                }
                SettingsHit::ActiveScrollNext => {
                    if let Some(st) = &mut self.settings_state {
                        st.view.active_scroll += 1;
                    }
                }
                SettingsHit::SelectActiveItem(idx) => {
                    if let Some(st) = &mut self.settings_state {
                        st.view.selected_item_idx = idx;
                        st.view.right_tab = SettingsRightTab::Editor;
                    }
                }
                SettingsHit::MoveActivePrev(idx) => {
                    if self.mutate_nav_scene_items(cur_nav, |list| {
                        if idx > 0 && idx < list.len() {
                            list.swap(idx, idx - 1);
                            true
                        } else {
                            false
                        }
                    }) {
                        if let Some(st) = &mut self.settings_state {
                            st.view.selected_item_idx = idx.saturating_sub(1);
                            st.view.ensure_selected_active_visible(&self.config.smart_context);
                        }
                        config_changed = true;
                        context_changed = true;
                    }
                }
                SettingsHit::MoveActiveNext(idx) => {
                    if self.mutate_nav_scene_items(cur_nav, |list| {
                        if idx + 1 < list.len() {
                            list.swap(idx, idx + 1);
                            true
                        } else {
                            false
                        }
                    }) {
                        if let Some(st) = &mut self.settings_state {
                            st.view.selected_item_idx = idx + 1;
                            st.view.ensure_selected_active_visible(&self.config.smart_context);
                        }
                        config_changed = true;
                        context_changed = true;
                    }
                }
                SettingsHit::RemoveActiveItem(idx) => {
                    if self.mutate_nav_scene_items(cur_nav, |list| {
                        if idx < list.len() {
                            list.remove(idx);
                            true
                        } else {
                            false
                        }
                    }) {
                        config_changed = true;
                        context_changed = true;
                    }
                }
                SettingsHit::AddCustomItem => {
                    let mut added_idx = 0usize;
                    if self.mutate_nav_scene_items(cur_nav, |list| {
                        let initial = if cur_nav == SettingsNavTarget::TrackpadShortcuts {
                            "key:"
                        } else {
                            "key:CMD+R"
                        };
                        list.push(ContextActionItemConfig::new(
                            "自定义动作",
                            initial,
                            "primary",
                        ));
                        added_idx = list.len() - 1;
                        true
                    }) {
                        if let Some(st) = &mut self.settings_state {
                            st.view.selected_item_idx = added_idx;
                            st.view.right_tab = SettingsRightTab::Editor;
                            st.view.ensure_selected_active_visible(&self.config.smart_context);
                        }
                        config_changed = true;
                        context_changed = true;
                        self.start_settings_field_edit(
                            SettingsEditField::ItemAction,
                            None,
                            conn,
                            qh,
                        );
                    }
                }
                SettingsHit::SwitchRightTab(tab) => {
                    if let Some(st) = &mut self.settings_state {
                        st.view.right_tab = tab;
                    }
                }
                SettingsHit::LibScrollPrev => {
                    if let Some(st) = &mut self.settings_state {
                        st.view.lib_scroll = st.view.lib_scroll.saturating_sub(1);
                    }
                }
                SettingsHit::LibScrollNext => {
                    if let Some(st) = &mut self.settings_state {
                        st.view.lib_scroll += 1;
                    }
                }
                SettingsHit::AddLibraryCandidate(c_idx) => {
                    let lib = settings_library_for_nav(cur_nav);
                    if let Some(cand) = lib.get(c_idx).copied() {
                        let mut target_pos = 0usize;
                        let mut added = false;
                        self.mutate_nav_scene_items(cur_nav, |list| {
                            if let Some(existing) =
                                list.iter().position(|it| it.action == cand.action)
                            {
                                target_pos = existing;
                                false
                            } else {
                                list.push(ContextActionItemConfig::new(
                                    cand.label,
                                    cand.action,
                                    cand.style.to_config_str(),
                                ));
                                target_pos = list.len() - 1;
                                added = true;
                                true
                            }
                        });
                        if let Some(st) = &mut self.settings_state {
                            st.view.selected_item_idx = target_pos;
                            st.view.ensure_selected_active_visible(&self.config.smart_context);
                        }
                        if added {
                            config_changed = true;
                            context_changed = true;
                        }
                    }
                }
                SettingsHit::ApplyActionTemplate(t_idx) => {
                    if let Some(&(tlbl, tact, open_kb)) = cur_nav.action_templates().get(t_idx) {
                        if !open_kb && self.is_settings_editing() {
                            self.finish_settings_text_edit();
                        }
                        let mut changed_any = self.write_settings_field_value(
                            cur_nav,
                            cur_sel,
                            SettingsEditField::ItemAction,
                            tact.to_string(),
                        );
                        if !open_kb {
                            let cur_lbl = self.read_settings_field_value(
                                cur_nav,
                                cur_sel,
                                SettingsEditField::ItemLabel,
                            );
                            let preset_label = cur_nav == SettingsNavTarget::TrackpadShortcuts
                                && settings_library_for_nav(cur_nav)
                                    .iter()
                                    .any(|c| c.label == cur_lbl);
                            if preset_label || cur_lbl == "自定义动作" || cur_lbl.trim().is_empty()
                            {
                                changed_any |= self.write_settings_field_value(
                                    cur_nav,
                                    cur_sel,
                                    SettingsEditField::ItemLabel,
                                    tlbl.to_string(),
                                );
                            }
                        }
                        if changed_any {
                            config_changed = true;
                            context_changed = true;
                        }
                        if open_kb {
                            self.start_settings_field_edit(
                                SettingsEditField::ItemAction,
                                Some(tact.to_string()),
                                conn,
                                qh,
                            );
                        }
                    }
                }
                SettingsHit::SetItemStyle(s_idx) => {
                    if let Some(&(skey, _)) = SETTINGS_ITEM_STYLES.get(s_idx) {
                        if self.mutate_nav_scene_items(cur_nav, |list| {
                            if let Some(it) = list.get_mut(cur_sel) {
                                if it.style != skey {
                                    it.style = skey.to_string();
                                    return true;
                                }
                            }
                            false
                        }) {
                            config_changed = true;
                            context_changed = true;
                        }
                    }
                }
                SettingsHit::FinishFieldEdit => {
                    self.finish_settings_text_edit();
                }
                SettingsHit::ClearEditingField => {
                    if let Some(field) = self
                        .settings_state
                        .as_ref()
                        .and_then(|st| st.view.editing.as_ref().map(|(f, _)| *f))
                    {
                        if let Some(st) = &mut self.settings_state {
                            st.view.editing = Some((field, String::new()));
                        }
                        if self.write_settings_field_value(cur_nav, cur_sel, field, String::new()) {
                            config_changed = true;
                            context_changed = true;
                        }
                    }
                }
                _ => {}
            }

            if config_changed {
                self.save_config_file();
                self.flash_settings_saved();
            }
            if config_changed && cur_nav == SettingsNavTarget::TrackpadShortcuts {
                self.refresh_trackpad_zones(qh);
            } else if context_changed {
                self.reevaluate_cached_context(qh);
            }
            self.recompute_settings_layout();
        }

        if close {
            self.close_settings_window();
        }
        if open_agent_config {
            self.close_settings_window();
            self.ensure_agent_open_for_config(qh);
            self.open_agent_config_ui(qh);
        }
    }

    fn on_settings_touch_cancel(&mut self) {
        if let Some(st) = &mut self.settings_state {
            st.touches.clear();
            st.header_grab = None;
            st.window.needs_redraw = true;
        }
    }

    // ====================== 悬浮球触控 / 鼠标输入处理 ======================

    fn on_ball_press(&mut self, touch_id: Option<i32>, lx: f64, ly: f64) {
        self.on_ball_press_ext(touch_id, lx, ly, false);
    }

    fn on_ball_press_ext(&mut self, touch_id: Option<i32>, lx: f64, ly: f64, from_ring_hub: bool) {
        self.touch_activity();
        self.ball_press_from_ring_hub = from_ring_hub;

        // 若轮盘处于松手粘滞展开态，再次点悬浮球则直接收起轮盘
        if self.radial_state.as_ref().map(|r| r.sticky).unwrap_or(false) {
            self.ball_press_from_ring_hub = false;
            self.close_radial_menu();
            self.ball_gesture = BallGesture::Idle;
            return;
        }

        let Some(bw) = &mut self.ball_win else {
            return;
        };
        let origin_win_x = bw.pos.active_x;
        let origin_win_y = bw.pos.active_y;
        let gx = origin_win_x as f64 + lx;
        let gy = origin_win_y as f64 + ly;
        bw.needs_redraw = true;

        self.ball_gesture = BallGesture::Pressed {
            touch_id,
            down_at: Instant::now(),
            origin_win_x,
            origin_win_y,
            start_global_x: gx,
            start_global_y: gy,
            grab_offset_x: lx,
            grab_offset_y: ly,
        };
    }

    fn on_ball_motion(
        &mut self,
        touch_id: Option<i32>,
        lx: f64,
        ly: f64,
        conn: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        let Some(bw) = &self.ball_win else {
            return;
        };
        let cur_active_x = bw.pos.active_x;
        let cur_active_y = bw.pos.active_y;

        match self.ball_gesture.clone() {
            BallGesture::Pressed {
                touch_id: active_tid,
                origin_win_x,
                origin_win_y,
                start_global_x,
                start_global_y,
                grab_offset_x,
                grab_offset_y,
                ..
            } if active_tid == touch_id => {
                // Hyprland 的 wl_touch 在按下时锁存 touchSurfaceOrigin，拖动期间局部坐标均相对于按下时的窗口原点
                let (base_x, base_y) =
                    if Self::touch_latches_surface_origin(touch_id.is_some()) {
                        (origin_win_x, origin_win_y)
                    } else {
                        (cur_active_x, cur_active_y)
                    };
                let gx = base_x as f64 + lx;
                let gy = base_y as f64 + ly;
                let dist = ((gx - start_global_x).powi(2) + (gy - start_global_y).powi(2)).sqrt();
                if dist >= self.config.drag_threshold_px {
                    self.ball_press_from_ring_hub = false;
                    self.ball_gesture = BallGesture::Dragging {
                        touch_id,
                        origin_win_x,
                        origin_win_y,
                        grab_offset_x,
                        grab_offset_y,
                    };
                    let new_x = (gx - grab_offset_x).round() as i32;
                    let new_y = (gy - grab_offset_y).round() as i32;
                    let (cx, cy) = self.clamp_ball_pos(new_x, new_y);
                    if let Some(bw_mut) = &mut self.ball_win {
                        bw_mut.request_move(cx, cy, conn, qh);
                    }
                    self.reposition_context_bar_for_ball(cx, cy, qh);
                }
            }
            BallGesture::Dragging {
                touch_id: active_tid,
                origin_win_x,
                origin_win_y,
                grab_offset_x,
                grab_offset_y,
            } if active_tid == touch_id => {
                let (base_x, base_y) =
                    if Self::touch_latches_surface_origin(touch_id.is_some()) {
                        (origin_win_x, origin_win_y)
                    } else {
                        (cur_active_x, cur_active_y)
                    };
                let gx = base_x as f64 + lx;
                let gy = base_y as f64 + ly;
                let new_x = (gx - grab_offset_x).round() as i32;
                let new_y = (gy - grab_offset_y).round() as i32;
                let (cx, cy) = self.clamp_ball_pos(new_x, new_y);
                if let Some(bw_mut) = &mut self.ball_win {
                    bw_mut.request_move(cx, cy, conn, qh);
                }
                self.reposition_context_bar_for_ball(cx, cy, qh);
            }
            BallGesture::RadialHold {
                touch_id: active_tid,
                origin_win_x,
                origin_win_y,
            } if active_tid == touch_id => {
                let (base_x, base_y) =
                    if Self::touch_latches_surface_origin(touch_id.is_some()) {
                        (origin_win_x, origin_win_y)
                    } else {
                        (cur_active_x, cur_active_y)
                    };
                let gx = base_x as f64 + lx;
                let gy = base_y as f64 + ly;
                if let Some(rs) = &mut self.radial_state {
                    let next_sector = match rs.layout.hit_test_global(gx as f32, gy as f32, true) {
                        RadialHit::Sector(idx) => Some(idx),
                        RadialHit::Center | RadialHit::Outside => None,
                    };
                    if rs.active_sector != next_sector {
                        rs.active_sector = next_sector;
                        rs.window.needs_redraw = true;
                    }
                }
            }
            _ => {}
        }
    }

    fn on_ball_release(
        &mut self,
        touch_id: Option<i32>,
        conn: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        self.touch_activity();
        match self.ball_gesture.clone() {
            BallGesture::Pressed {
                touch_id: active_tid,
                ..
            } if active_tid == touch_id => {
                // 短按：
                // 1) 若当前处于 `🖍 划词` 绿圈就绪态，单击悬浮球直接取消划词并恢复纯净单球；
                // 2) 若从快捷圆环/感应环中心点按，320ms 内快速连点第 2 下直接开关上次面板（双击手势），否则收起圆环；
                // 3) 待命单球态下按 ball_tap_mode 执行（默认展开智能快捷圆环，点完即收）。
                let from_ring_hub =
                    std::mem::replace(&mut self.ball_press_from_ring_hub, false);
                self.ball_gesture = BallGesture::Idle;
                if let Some(bw) = &mut self.ball_win {
                    bw.needs_redraw = true;
                }
                if self.context_engine.last_snapshot.touch_select_armed {
                    self.quick_ring_open = false;
                    self.last_ball_tap_at = None;
                    self.disarm_touch_select();
                    self.reevaluate_cached_context(qh);
                    return;
                }
                if from_ring_hub {
                    let is_double_tap = self
                        .last_ball_tap_at
                        .map(|t| Instant::now().duration_since(t) <= Duration::from_millis(320))
                        .unwrap_or(false);
                    self.last_ball_tap_at = None;
                    if is_double_tap {
                        self.quick_ring_open = false;
                        self.toggle_last_panel_layout(qh);
                        self.reevaluate_cached_context(qh);
                        return;
                    }
                    if self.quick_ring_open {
                        self.quick_ring_open = false;
                        self.sync_context_ui(qh);
                    } else {
                        self.context_engine.collapse_ring();
                        self.reevaluate_cached_context(qh);
                    }
                    return;
                }
                self.handle_ball_tap(qh);
            }
            BallGesture::Dragging {
                touch_id: active_tid,
                ..
            } if active_tid == touch_id => {
                self.ball_gesture = BallGesture::Idle;
                let bsize = self.ball_surface_size() as i32;
                let edge_snap = self.config.edge_snap;
                let snap_dist = self.config.edge_snap_distance_px;
                let screen_w = self.screen_w as i32;
                let screen_h = self.screen_h as i32;
                let mut snapped_pos: Option<(i32, i32)> = None;
                if let Some(bw) = &mut self.ball_win {
                    let mut final_x = bw.pos.target_x;
                    let mut final_y = bw.pos.target_y;
                    if edge_snap {
                        let (sx, sy) = Self::snap_ball_pos(
                            final_x, final_y, bsize, screen_w, screen_h, snap_dist,
                        );
                        if sx != final_x || sy != final_y {
                            final_x = sx;
                            final_y = sy;
                            bw.request_move(final_x, final_y, conn, qh);
                        }
                    }
                    bw.needs_redraw = true;
                    self.persist.ball_x = Some(final_x);
                    self.persist.ball_y = Some(final_y);
                    self.persist.save();
                    snapped_pos = Some((final_x, final_y));
                }
                if let Some((fx, fy)) = snapped_pos {
                    self.reposition_context_bar_for_ball(fx, fy, qh);
                }
            }
            BallGesture::RadialHold {
                touch_id: active_tid,
                ..
            } if active_tid == touch_id => {
                self.ball_gesture = BallGesture::Idle;
                let chosen = self.radial_state.as_ref().and_then(|r| r.active_sector);
                if let Some(idx) = chosen {
                    let action_str = self
                        .radial_state
                        .as_ref()
                        .and_then(|rs| rs.items.get(idx))
                        .map(|i| i.action.clone());
                    self.close_radial_menu();
                    if let Some(act) = action_str {
                        self.dispatch_radial_action(&act, conn, qh);
                    }
                } else if let Some(rs) = &mut self.radial_state {
                    // 在中心死区原地松手 -> 转为粘滞展开态，允许直接点选扇区
                    rs.sticky = true;
                    rs.window.set_full_input_region();
                    rs.window.needs_redraw = true;
                }
            }
            _ => {}
        }
    }

    // ====================== 轮盘粘滞点选输入处理 ======================

    fn on_radial_tap(
        &mut self,
        lx: f64,
        ly: f64,
        conn: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        self.touch_activity();
        let hit = self
            .radial_state
            .as_ref()
            .map(|rs| rs.layout.hit_test_local(lx as f32, ly as f32, false));
        match hit {
            Some(RadialHit::Sector(idx)) => {
                let action_str = self
                    .radial_state
                    .as_ref()
                    .and_then(|rs| rs.items.get(idx))
                    .map(|i| i.action.clone());
                if let Some(act) = action_str {
                    if Self::is_layout_picker_action(&act) {
                        self.open_layout_picker(qh);
                    } else {
                        self.close_radial_menu();
                        self.dispatch_radial_action(&act, conn, qh);
                    }
                } else {
                    self.close_radial_menu();
                }
            }
            _ => {
                self.close_radial_menu();
            }
        }
    }

    // ====================== 虚拟触控板多指输入处理 ======================

    fn next_shortcut_hold(&self) -> Option<(i32, Instant)> {
        let (&id, point) = self
            .trackpad_state
            .as_ref()?
            .touches
            .iter()
            .filter(|(_, p)| p.zone.is_shortcut())
            .min_by_key(|(_, p)| p.down_at)?;
        let deadline = point
            .down_at
            .checked_add(Duration::from_millis(self.config.long_press_ms))?;
        Some((id, deadline))
    }

    fn advance_shortcut_hold(&mut self, now: Instant, qh: &QueueHandle<Self>) {
        while let Some((id, deadline)) = self.next_shortcut_hold() {
            if now < deadline {
                break;
            }
            // 消费已长按的触点，避免松手时执行原来的动作或翻页。
            let Some(tp) = &mut self.trackpad_state else {
                break;
            };
            let Some(point) = tp.touches.remove(&id) else {
                break;
            };
            tp.window.needs_redraw = true;
            if point.max_move < 12.0 {
                self.open_shortcut_settings(point.zone, qh);
                break;
            }
        }
    }

    fn on_trackpad_right_click(&mut self, lx: f64, ly: f64, qh: &QueueHandle<Self>) {
        if let Some(tp) = &self.trackpad_state {
            self.open_shortcut_settings(tp.zones.hit_test(lx, ly), qh);
        }
    }

    fn open_shortcut_settings(&mut self, hit: TrackpadHit, qh: &QueueHandle<Self>) {
        let (index, tab) = match hit {
            TrackpadHit::Shortcut(index) => (index, SettingsRightTab::Editor),
            TrackpadHit::NextShortcutPage | TrackpadHit::ShortcutGap => {
                (0, SettingsRightTab::Library)
            }
            _ => return,
        };
        self.touch_activity();
        self.close_radial_menu();
        if let Some(tp) = &mut self.trackpad_state {
            tp.touches.retain(|_, p| !p.zone.is_shortcut());
            tp.window.needs_redraw = true;
        }
        self.set_voice_key_capture(false);
        self.on_settings_touch_cancel();
        self.open_settings_at_nav(qh, SettingsNavTarget::TrackpadShortcuts, true);
        if let Some(st) = &mut self.settings_state {
            st.view.selected_item_idx = index;
            st.view.right_tab = tab;
            st.view
                .ensure_selected_active_visible(&self.config.smart_context);
            self.recompute_settings_layout();
        }
    }

    fn drag_lock_deadline(&self) -> Option<Instant> {
        let tp = self.trackpad_state.as_ref()?;
        self.input_engine
            .drag_locked
            .then_some(tp.last_drag_activity + DRAG_LOCK_IDLE_TIMEOUT)
    }

    // No new touch is guaranteed after a cancelled drag. Forget the contacts
    // that owned it so a late up cannot turn into a click or block the next tap.
    fn interrupt_drag_lock(&mut self, qh: &QueueHandle<Self>) {
        if !self.input_engine.drag_locked {
            return;
        }
        self.input_engine.release_all_buttons();
        if let Some(bw) = &mut self.ball_win {
            bw.needs_redraw = true;
        }
        let Some(tp) = &mut self.trackpad_state else {
            return;
        };
        let had_pad = tp.touch_indicator.is_some();
        tp.touches.retain(|&id, pt| {
            if !pt.is_drag_contact() {
                return true;
            }
            if id == -100 {
                #[cfg(target_os = "linux")]
                {
                    self.pointer_left_down = false;
                }
                #[cfg(target_os = "macos")]
                {
                    self.mac_pointer_grab = None;
                    self.input_engine.end_trackpad_capture();
                }
            }
            #[cfg(target_os = "macos")]
            if id > 0 && self.mac_direct_touches.remove(&id).is_some() && !tp.window.handle.is_null() {
                unsafe {
                    crate::macos::gg_macos_cancel_direct_touch(tp.window.handle, id);
                }
            }
            false
        });
        tp.last_single_tap = None;
        tp.btn_left_finger_held = false;
        tp.double_tap_dragging = false;
        tp.two_finger_gesture = false;
        tp.two_finger_start = None;
        tp.two_finger_last_center = None;
        tp.two_finger_moved = 0.0;
        tp.touch_indicator = None;
        tp.window.needs_redraw = true;
        if had_pad {
            self.input_engine.scroll_stop();
            self.on_trackpad_pad_fingers_idle(Instant::now(), qh);
        }
    }

    fn on_trackpad_touch_down(
        &mut self,
        id: i32,
        lx: f64,
        ly: f64,
        conn: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        self.touch_activity();
        if self.radial_state.is_some() {
            self.close_radial_menu();
        }
        let external_secure = self.is_external_secure_input();
        let mut voice_down = false;
        let mut pointer_mod_used = false;
        let Some(tp) = &mut self.trackpad_state else {
            return;
        };
        let was_pad_empty = !tp
            .touches
            .values()
            .any(|p| p.zone == TrackpadHit::MainPad);

        // A second contact may start a drag, click or scroll at the current hotspot.
        #[cfg(target_os = "macos")]
        self.input_engine.finish_direct_move();

        let mut zone = tp.zones.hit_test(lx, ly);
        if (zone == TrackpadHit::HeaderDrag && tp.header_grab.is_some())
            || (zone == TrackpadHit::ResizeHandle && tp.resize_grab.is_some())
        {
            zone = TrackpadHit::Background;
        }
        let gx = tp.window.pos.active_x as f64 + lx;
        let gy = tp.window.pos.active_y as f64 + ly;
        let now = Instant::now();

        match zone {
            TrackpadHit::Shortcut(_) | TrackpadHit::NextShortcutPage | TrackpadHit::ShortcutGap => {
                tp.last_single_tap = None;
                tp.window.needs_redraw = true;
            }
            TrackpadHit::HeaderDrag => {
                tp.header_grab = Some((tp.window.pos.active_x, tp.window.pos.active_y, lx, ly));
            }
            TrackpadHit::VoiceBtn => {
                if !external_secure {
                    tp.voice_flash_until = Some(now + Duration::from_millis(160));
                    tp.voice_touch_id = Some(id);
                    tp.window.needs_redraw = true;
                    voice_down = true;
                }
            }
            TrackpadHit::BtnLeft | TrackpadHit::BtnDragLock => {
                if self.input_engine.drag_locked {
                    // The other finger may still be down on the pad.
                    self.interrupt_drag_lock(qh);
                    self.note_keyboard_held_modifiers_used();
                    return;
                }
                tp.last_single_tap = None;
                if zone == TrackpadHit::BtnDragLock {
                    tp.last_drag_activity = now;
                    self.input_engine.begin_drag_lock();
                } else {
                    tp.btn_left_finger_held = true;
                    self.input_engine.set_left_button(true);
                }
                pointer_mod_used = true;
                tp.window.needs_redraw = true;
                if let Some(bw) = &mut self.ball_win {
                    bw.needs_redraw = true;
                }
            }
            TrackpadHit::BtnRight => {
                self.input_engine.click_button(BTN_RIGHT);
                pointer_mod_used = true;
                tp.right_flash_until = Some(now + Duration::from_millis(140));
                tp.window.needs_redraw = true;
            }
            TrackpadHit::MainPad => {
                tp.last_drag_activity = now;
                tp.touch_indicator = Some((lx as f32, ly as f32));
                tp.window.needs_redraw = true;

                // 检查双击拖拽手势（单指刚轻触后 280ms 内再次按下）
                if let Some((last_t, tap_x, tap_y)) = tp.last_single_tap.take() {
                    let dt = now.duration_since(last_t);
                    let dpos = ((lx - tap_x).powi(2) + (ly - tap_y).powi(2)).sqrt();
                    if dt <= Duration::from_millis(280) && dpos <= 28.0 {
                        tp.double_tap_dragging = true;
                        self.input_engine.set_left_button(true);
                        pointer_mod_used = true;
                    }
                }
            }
            TrackpadHit::ResizeHandle => {
                tp.resize_grab = Some(ResizeGrab {
                    orig_win_x: tp.window.pos.active_x,
                    orig_win_y: tp.window.pos.active_y,
                    start_lx: lx,
                    start_ly: ly,
                    start_w: tp.zones.width.round() as u32,
                    start_h: tp.zones.height.round() as u32,
                });
                tp.window.needs_redraw = true;
            }
            TrackpadHit::CloseBtn
            | TrackpadHit::ScrollStrip
            | TrackpadHit::ZoomOutBtn
            | TrackpadHit::ZoomResetBtn
            | TrackpadHit::ZoomInBtn
            | TrackpadHit::SwitchKeyboardBtn
            | TrackpadHit::SwitchNineGridBtn
            | TrackpadHit::SwitchAgentBtn
            | TrackpadHit::SettingsBtn
            | TrackpadHit::Background => {}
        }

        tp.touches.insert(
            id,
            TrackpadTouchPoint {
                zone,
                start_lx: lx,
                start_ly: ly,
                last_lx: lx,
                last_ly: ly,
                start_global_x: gx,
                start_global_y: gy,
                down_at: now,
                max_move: 0.0,
            },
        );

        // 检查主触控区内是否进入双指手势（双指滚轮 / 双指轻点右键）
        let pad_fingers: Vec<(f64, f64)> = tp
            .touches
            .values()
            .filter(|p| p.zone == TrackpadHit::MainPad)
            .map(|p| (p.last_lx, p.last_ly))
            .collect();
        if zone == TrackpadHit::MainPad && pad_fingers.len() == 2 {
            if tp.double_tap_dragging {
                tp.double_tap_dragging = false;
                if !self.input_engine.drag_locked && !tp.btn_left_finger_held {
                    self.input_engine.set_left_button(false);
                }
            }
            #[cfg(target_os = "macos")]
            self.input_engine.warp_to_target();
            let cx = (pad_fingers[0].0 + pad_fingers[1].0) * 0.5;
            let cy = (pad_fingers[0].1 + pad_fingers[1].1) * 0.5;
            tp.two_finger_gesture = true;
            tp.two_finger_start = Some(now);
            tp.two_finger_last_center = Some((cx, cy));
            tp.two_finger_moved = 0.0;
        } else if zone == TrackpadHit::MainPad && pad_fingers.len() > 2 {
            // 新手指加入时重置上帧中心点，防止质心突变导致滚轮跳变
            tp.two_finger_last_center = None;
        }

        if pointer_mod_used {
            self.note_keyboard_held_modifiers_used();
        }

        if zone == TrackpadHit::MainPad && was_pad_empty {
            self.cursor_shake_detector.reset();
            self.pad_cursor_sliding = false;
            let idle_expired = self.last_pad_touch_ended_at.map_or(true, |t| {
                now.saturating_duration_since(t)
                    >= Duration::from_millis(CURSOR_BEACON_COOLDOWN_MS)
            });
            let fire_beacon = self.cursor_locator_disrupted || idle_expired;
            self.cursor_locator_disrupted = false;
            #[cfg(target_os = "linux")]
            if fire_beacon && self.config.trackpad.locator_mode().has_beacon() {
                self.input_engine.nudge_cursor();
            }
            self.sync_cursor_beacon_overlay(now, fire_beacon, true, qh);
        } else if matches!(
            zone,
            TrackpadHit::BtnLeft | TrackpadHit::BtnRight | TrackpadHit::BtnDragLock
        ) {
            if let Some(cb) = &mut self.cursor_beacon_state {
                if cb.visual.show_halo && cb.visual.halo_dimmed {
                    cb.visual.halo_dimmed = false;
                    cb.halo_idle_since = Some(now);
                    cb.window.needs_redraw = true;
                }
            }
        }

        if voice_down {
            let hold_active = self.trigger_voice_down(conn, qh);
            if let Some(tp) = &mut self.trackpad_state {
                if !hold_active {
                    tp.voice_touch_id = None;
                }
                tp.window.needs_redraw = true;
            }
        }
    }

    fn on_trackpad_touch_motion(
        &mut self,
        id: i32,
        lx: f64,
        ly: f64,
        conn: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        let mut target_scale: Option<f32> = None;
        let mut pointer_mod_used = false;
        let mut single_pad_move: Option<(f64, f64)> = None;
        let Some(tp) = &mut self.trackpad_state else {
            return;
        };
        let gx = tp.window.pos.active_x as f64 + lx;
        let gy = tp.window.pos.active_y as f64 + ly;

        let Some(pt) = tp.touches.get_mut(&id) else {
            return;
        };
        let zone = pt.zone;
        let dx = lx - pt.last_lx;
        let dy = ly - pt.last_ly;
        pt.last_lx = lx;
        pt.last_ly = ly;
        let move_from_start =
            ((gx - pt.start_global_x).powi(2) + (gy - pt.start_global_y).powi(2)).sqrt();
        if move_from_start > pt.max_move {
            pt.max_move = move_from_start;
        }

        match zone {
            TrackpadHit::Shortcut(_) | TrackpadHit::NextShortcutPage | TrackpadHit::ShortcutGap => {
                // 滑出按键即取消，后续移动不能变成触控板手势或触发邻键。
                if tp.zones.hit_test(lx, ly) != zone {
                    pt.zone = TrackpadHit::Background;
                    tp.window.needs_redraw = true;
                }
            }
            TrackpadHit::HeaderDrag => {
                if let Some((orig_x, orig_y, ox, oy)) = tp.header_grab {
                    let (base_x, base_y) = if Self::touch_latches_surface_origin(id >= 0) {
                        (orig_x, orig_y)
                    } else {
                        (tp.window.pos.active_x, tp.window.pos.active_y)
                    };
                    let nx = (base_x as f64 + lx - ox).round() as i32;
                    let ny = (base_y as f64 + ly - oy).round() as i32;
                    let tw = tp.zones.width.round() as i32;
                    let th = tp.zones.height.round() as i32;
                    let (cx, cy) = self.clamp_rect_pos(nx, ny, tw, th);
                    if let Some(tp_mut) = &mut self.trackpad_state {
                        tp_mut.window.request_move(cx, cy, conn, qh);
                    }
                }
            }
            TrackpadHit::ResizeHandle => {
                if let Some(grab) = tp.resize_grab {
                    let (base_x, base_y) = if Self::touch_latches_surface_origin(id >= 0) {
                        (grab.orig_win_x, grab.orig_win_y)
                    } else {
                        (tp.window.pos.active_x, tp.window.pos.active_y)
                    };
                    let start_gx = grab.orig_win_x as f64 + grab.start_lx;
                    let start_gy = grab.orig_win_y as f64 + grab.start_ly;
                    let cur_gx = base_x as f64 + lx;
                    let cur_gy = base_y as f64 + ly;
                    let dx = cur_gx - start_gx;
                    let dy = cur_gy - start_gy;
                    let aspect = (grab.start_w as f64) / (grab.start_h as f64).max(1.0);
                    let delta_w = if dx.abs() >= (dy * aspect).abs() {
                        dx
                    } else {
                        dy * aspect
                    };
                    let target_w = (grab.start_w as f64 + delta_w).max(160.0);
                    target_scale = Some(TrackpadZones::scale_from_target_width(
                        &self.config.trackpad,
                        target_w,
                        self.screen_w,
                        self.screen_h,
                    ));
                }
            }
            TrackpadHit::ScrollStrip => {
                let sign = if self.config.trackpad.natural_scroll {
                    -1.0
                } else {
                    1.0
                };
                let scroll_dy = dy * sign * self.config.trackpad.scroll_speed * 1.4;
                self.input_engine.scroll(0.0, scroll_dy);
                if dy.abs() > 1e-4 {
                    pointer_mod_used = true;
                }
            }
            TrackpadHit::MainPad => {
                if self.input_engine.drag_locked {
                    tp.last_drag_activity = Instant::now();
                }
                let pad_fingers: Vec<(f64, f64)> = tp
                    .touches
                    .values()
                    .filter(|p| p.zone == TrackpadHit::MainPad)
                    .map(|p| (p.last_lx, p.last_ly))
                    .collect();

                if pad_fingers.len() >= 2 {
                    let inv_n = 1.0 / (pad_fingers.len() as f64);
                    let (sum_x, sum_y) = pad_fingers
                        .iter()
                        .fold((0.0, 0.0), |(ax, ay), &(fx, fy)| (ax + fx, ay + fy));
                    let cx = sum_x * inv_n;
                    let cy = sum_y * inv_n;
                    if let Some((prev_cx, prev_cy)) = tp.two_finger_last_center {
                        let cdx = cx - prev_cx;
                        let cdy = cy - prev_cy;
                        let cstep = (cdx * cdx + cdy * cdy).sqrt();
                        tp.two_finger_moved += cstep;
                        let sign = if self.config.trackpad.natural_scroll {
                            -1.0
                        } else {
                            1.0
                        };
                        let sp = self.config.trackpad.scroll_speed * 1.25;
                        self.input_engine.scroll(cdx * sign * sp, cdy * sign * sp);
                        if cstep > 1e-4 {
                            pointer_mod_used = true;
                        }
                    }
                    tp.two_finger_last_center = Some((cx, cy));
                    tp.touch_indicator = Some((cx as f32, cy as f32));
                    tp.window.needs_redraw = true;
                } else if !tp.two_finger_gesture {
                    let pr = tp.zones.pad_rect;
                    let ind_x = lx.clamp(pr.0 + 6.0, (pr.0 + pr.2 - 6.0).max(pr.0 + 6.0)) as f32;
                    let ind_y = ly.clamp(pr.1 + 6.0, (pr.1 + pr.3 - 6.0).max(pr.1 + 6.0)) as f32;
                    #[cfg(target_os = "linux")]
                    if tp.touch_indicator.map_or(true, |(px, py)| {
                        (px - ind_x).abs() >= 0.6 || (py - ind_y).abs() >= 0.6
                    }) {
                        tp.window.needs_redraw = true;
                    }
                    tp.touch_indicator = Some((ind_x, ind_y));
                    self.input_engine.move_pointer_accel(
                        dx,
                        dy,
                        self.config.trackpad.sensitivity,
                        self.config.trackpad.acceleration,
                        id >= 0,
                    );
                    if (dx * dx + dy * dy) > 1e-8 {
                        pointer_mod_used = true;
                        single_pad_move = Some((dx, dy));
                    }
                }
            }
            _ => {}
        }

        if let Some((mdx, mdy)) = single_pad_move {
            let now = Instant::now();
            self.pad_cursor_sliding = true;
            #[cfg(target_os = "linux")]
            if let Some((adx, ady)) = crate::input::compute_pointer_accel_delta(
                mdx,
                mdy,
                self.config.trackpad.sensitivity,
                self.config.trackpad.acceleration,
            ) {
                if let Some((cx, cy)) = &mut self.linux_cursor_estimate {
                    *cx = (*cx + adx).clamp(0.0, self.screen_w as f64);
                    *cy = (*cy + ady).clamp(0.0, self.screen_h as f64);
                }
            }
            let shook = self.cursor_shake_detector.feed(mdx, mdy, now);
            if shook && self.config.trackpad.locator_mode().has_beacon() {
                #[cfg(target_os = "linux")]
                self.input_engine.nudge_cursor();
                self.sync_cursor_beacon_overlay(now, true, true, qh);
            } else if self
                .cursor_beacon_state
                .as_ref()
                .is_some_and(|cb| cb.beacon_started_at.is_some())
            {
                self.sync_cursor_beacon_overlay(now, false, false, qh);
            } else {
                self.hide_cursor_beacon_visual();
            }
        }

        if pointer_mod_used {
            self.note_keyboard_held_modifiers_used();
        }
        if let Some(sc) = target_scale {
            self.apply_trackpad_scale(sc, false);
        }
    }

    fn on_trackpad_touch_up(&mut self, id: i32, conn: &Connection, qh: &QueueHandle<Self>) {
        self.touch_activity();
        // 事件队列繁忙时，抬起事件可能比到期的定时器先送达。
        self.advance_shortcut_hold(Instant::now(), qh);
        let mut should_close_trackpad = false;
        let mut shortcut = None;
        let mut toggle_panel: Option<ModeId> = None;
        let mut scale_request: Option<f32> = None;
        let mut should_save_geom = false;
        let mut open_settings = false;
        let mut voice_up = false;
        let mut pointer_mod_used = false;
        let mut pad_became_idle_at: Option<Instant> = None;
        let step = self.config.trackpad.scale_step.clamp(0.04, 0.35);
        let default_scale = self.config.trackpad.scale;

        if let Some(tp) = &mut self.trackpad_state {
            if tp.voice_touch_id == Some(id) {
                voice_up = true;
            }
            let Some(pt) = tp.touches.remove(&id) else {
                if voice_up {
                    self.release_trackpad_voice(Some(conn));
                }
                return;
            };
            let now = Instant::now();
            let elapsed = now.duration_since(pt.down_at);

            match pt.zone {
                TrackpadHit::Shortcut(idx) => {
                    tp.window.needs_redraw = true;
                    if tp.zones.hit_test(pt.last_lx, pt.last_ly) == pt.zone {
                        shortcut = self
                            .config
                            .trackpad
                            .shortcuts
                            .get(idx)
                            .map(|item| item.action.clone());
                    }
                }
                TrackpadHit::NextShortcutPage => {
                    if tp.zones.hit_test(pt.last_lx, pt.last_ly) == pt.zone {
                        tp.zones.next_shortcut_page();
                        tp.touches.retain(|_, p| !p.zone.is_shortcut());
                    }
                    tp.window.needs_redraw = true;
                }
                TrackpadHit::CloseBtn => {
                    if pt.max_move < 18.0 {
                        should_close_trackpad = true;
                    }
                }
                TrackpadHit::SwitchKeyboardBtn => {
                    if pt.max_move < 20.0 {
                        toggle_panel = Some(ModeId::Keyboard);
                    }
                }
                TrackpadHit::SwitchNineGridBtn => {
                    if pt.max_move < 20.0 {
                        toggle_panel = Some(ModeId::NineGrid);
                    }
                }
                TrackpadHit::SwitchAgentBtn => {
                    if pt.max_move < 20.0 {
                        toggle_panel = Some(ModeId::Agent);
                    }
                }
                TrackpadHit::SettingsBtn => {
                    if pt.max_move < 20.0 {
                        open_settings = true;
                    }
                }
                TrackpadHit::ZoomOutBtn => {
                    if pt.max_move < 20.0 {
                        scale_request = Some(tp.zones.scale as f32 - step);
                    }
                }
                TrackpadHit::ZoomInBtn => {
                    if pt.max_move < 20.0 {
                        scale_request = Some(tp.zones.scale as f32 + step);
                    }
                }
                TrackpadHit::ZoomResetBtn => {
                    if pt.max_move < 20.0 {
                        scale_request = Some(default_scale);
                    }
                }
                TrackpadHit::HeaderDrag => {
                    tp.header_grab = None;
                    should_save_geom = true;
                }
                TrackpadHit::ResizeHandle => {
                    tp.resize_grab = None;
                    tp.window.needs_redraw = true;
                    if pt.max_move < 10.0 {
                        if tp
                            .last_resize_tap_at
                            .map(|t| now.duration_since(t) <= Duration::from_millis(380))
                            .unwrap_or(false)
                        {
                            tp.last_resize_tap_at = None;
                            scale_request = Some(default_scale);
                        } else {
                            tp.last_resize_tap_at = Some(now);
                        }
                    } else {
                        tp.last_resize_tap_at = None;
                    }
                    should_save_geom = true;
                }
                TrackpadHit::BtnLeft => {
                    tp.btn_left_finger_held = tp
                        .touches
                        .values()
                        .any(|p| p.zone == TrackpadHit::BtnLeft);
                    if !tp.btn_left_finger_held
                        && !tp.double_tap_dragging
                        && !self.input_engine.drag_locked
                    {
                        self.input_engine.set_left_button(false);
                    }
                    tp.window.needs_redraw = true;
                }
                TrackpadHit::ScrollStrip => {
                    self.input_engine.scroll_stop();
                }
                TrackpadHit::MainPad => {
                    tp.last_drag_activity = now;
                    let remaining_pad_fingers = tp
                        .touches
                        .values()
                        .filter(|p| p.zone == TrackpadHit::MainPad)
                        .count();

                    if remaining_pad_fingers == 0 {
                        pad_became_idle_at = Some(now);
                        tp.touch_indicator = None;
                        tp.window.needs_redraw = true;

                        if tp.two_finger_gesture {
                            // 双指同时释放：若移动极小且时间短 -> 触发右键点击
                            if let Some(t2) = tp.two_finger_start {
                                if now.duration_since(t2) <= Duration::from_millis(260)
                                    && tp.two_finger_moved < 12.0
                                {
                                    self.input_engine.click_button(BTN_RIGHT);
                                    pointer_mod_used = true;
                                    tp.right_flash_until = Some(now + Duration::from_millis(140));
                                } else {
                                    self.input_engine.scroll_stop();
                                }
                            }
                            tp.two_finger_gesture = false;
                            tp.two_finger_start = None;
                            tp.two_finger_last_center = None;
                            tp.two_finger_moved = 0.0;
                        } else if tp.double_tap_dragging {
                            tp.double_tap_dragging = false;
                            tp.last_single_tap = None;
                            if !self.input_engine.drag_locked && !tp.btn_left_finger_held {
                                self.input_engine.set_left_button(false);
                            }
                        } else if !tp.btn_left_finger_held
                            && elapsed <= Duration::from_millis(230)
                            && pt.max_move < 9.0
                        {
                            // 解锁轻点只松开左键，不能成为下一次双击拖动的第一击。
                            tp.last_single_tap = (!self.input_engine.drag_locked)
                                .then_some((now, pt.start_lx, pt.start_ly));
                            self.input_engine.click_button(BTN_LEFT);
                            pointer_mod_used = true;
                            if let Some(bw) = &mut self.ball_win {
                                bw.needs_redraw = true;
                            }
                        }
                    } else {
                        tp.two_finger_last_center = None;
                    }
                }
                TrackpadHit::VoiceBtn
                | TrackpadHit::BtnDragLock
                | TrackpadHit::BtnRight
                | TrackpadHit::ShortcutGap
                | TrackpadHit::Background => {}
            }
        }

        if pointer_mod_used {
            self.note_keyboard_held_modifiers_used();
        }
        if let Some(idle_at) = pad_became_idle_at {
            if !should_close_trackpad {
                self.on_trackpad_pad_fingers_idle(idle_at, qh);
            }
        }
        if voice_up {
            self.release_trackpad_voice(Some(conn));
        }

        if let Some(action) = shortcut {
            #[cfg(target_os = "macos")]
            if let Some(tp) = &mut self.trackpad_state {
                if !tp.prepare_screenshot_action(&action) {
                    return;
                }
            }
            self.dispatch_radial_action(&action, conn, qh);
            if TrackpadState::is_escape_shortcut(&action) {
                self.interrupt_drag_lock(qh);
            }
        }
        if let Some(sc) = scale_request {
            self.apply_trackpad_scale(sc, true);
        }
        if should_save_geom {
            self.save_current_layout_geometry();
        }
        if open_settings {
            self.open_settings_at_nav(qh, SettingsNavTarget::EdgeGestures, true);
        }
        if let Some(panel) = toggle_panel {
            if panel == ModeId::Agent {
                self.toggle_input_deck_from_trackpad(qh);
            } else {
                self.toggle_panel_in_layout(panel, qh);
            }
        }
        if should_close_trackpad {
            self.close_single_panel(ModeId::Mouse, qh);
        }
    }

    // ====================== 悬浮可缩放 87 键虚拟键盘输入处理 ======================

    fn on_keyboard_touch_down(
        &mut self,
        id: i32,
        lx: f64,
        ly: f64,
        conn: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        self.touch_activity();
        self.note_cursor_locator_disrupted();
        if self.radial_state.is_some() {
            self.close_radial_menu();
        }

        let aux_input = self
            .keyboard_state
            .as_ref()
            .map(|kb| kb.aux_config_input)
            .unwrap_or(false);
        let route_to_config_text =
            aux_input || self.is_agent_config_editing() || self.is_settings_editing();
        let mut shortcut_action: Option<String> = None;
        let mut sync_mods = None;
        let mut press_key = None;
        let mut text_op: Option<TextOp> = None;
        let mut redraw_ball = false;
        let repeat_delay = Duration::from_millis(self.config.keyboard.repeat_delay_ms.max(120));

        let mut captured_spec_from_vk: Option<String> = None;
        if let Some(kb) = &mut self.keyboard_state {
            if self.capturing_voice_key {
                if let KeyboardHit::Key(k_idx) = kb.layout.hit_test(lx, ly) {
                    if let Some(spec) = KEYS_87.get(k_idx).copied() {
                        if !matches!(spec.kind, KeyKind::CapsLock) {
                            let dep = match spec.kind {
                                KeyKind::Modifier(_) => 0,
                                _ => kb.modifiers.effective_modifiers().depressed_mask(),
                            };
                            captured_spec_from_vk = evdev_to_voice_key_spec(spec.keycode, dep);
                            kb.modifiers.consume_after_normal_key();
                        }
                    }
                }
            }
        }
        if let Some(spec) = captured_spec_from_vk {
            self.apply_captured_voice_key(spec);
            return;
        }

        #[cfg(target_os = "macos")]
        let secure_input = self.is_external_secure_input();
        if let Some(kb) = &mut self.keyboard_state {
            let mut hit = kb.layout.hit_test(lx, ly);
            if (hit == KeyboardHit::HeaderDrag && kb.header_grab.is_some())
                || (hit == KeyboardHit::ResizeHandle && kb.resize_grab.is_some())
            {
                hit = KeyboardHit::Background;
            }
            let gx = kb.window.pos.active_x as f64 + lx;
            let gy = kb.window.pos.active_y as f64 + ly;
            let now = Instant::now();

            match hit {
                KeyboardHit::HeaderDrag => {
                    if !kb.aux_config_input {
                        kb.header_grab =
                            Some((kb.window.pos.active_x, kb.window.pos.active_y, lx, ly));
                    }
                }
                KeyboardHit::ResizeHandle => {
                    if !kb.aux_config_input {
                        kb.resize_grab = Some(ResizeGrab {
                            orig_win_x: kb.window.pos.active_x,
                            orig_win_y: kb.window.pos.active_y,
                            start_lx: lx,
                            start_ly: ly,
                            start_w: kb.layout.width,
                            start_h: kb.layout.height,
                        });
                        kb.window.needs_redraw = true;
                    }
                }
                KeyboardHit::Shortcut(sc_idx) => {
                    if !route_to_config_text {
                        kb.repeat_state = None;
                        kb.shortcut_flash = Some((sc_idx, now + Duration::from_millis(160)));
                        kb.window.needs_redraw = true;
                        shortcut_action = self
                            .config
                            .keyboard
                            .shortcuts
                            .get(sc_idx)
                            .map(|s| s.action.clone());
                    }
                }
                KeyboardHit::Key(k_idx) => {
                    if let Some(spec) = KEYS_87.get(k_idx).copied() {
                        kb.window.needs_redraw = true;
                        if route_to_config_text {
                            // 配置界面文本输入（含同屏展开的真实 87 键键盘）：按键改写当前编辑字段，不注入到外部应用
                            match spec.kind {
                                KeyKind::Modifier(mk) => {
                                    kb.modifiers.on_mod_press(mk);
                                    redraw_ball = true;
                                }
                                KeyKind::CapsLock => {
                                    kb.modifiers.toggle_caps_lock();
                                    redraw_ball = true;
                                }
                                KeyKind::Alpha(ch) => {
                                    let upper = kb.modifiers.is_shift_active()
                                        ^ kb.modifiers.caps_locked;
                                    let c = if upper {
                                        ch.to_ascii_uppercase()
                                    } else {
                                        ch
                                    };
                                    text_op = Some(TextOp::Push(c.to_string()));
                                    kb.modifiers.consume_after_normal_key();
                                }
                                KeyKind::Dual => {
                                    let s = if kb.modifiers.is_shift_active() {
                                        spec.secondary.unwrap_or(spec.primary)
                                    } else {
                                        spec.primary
                                    };
                                    text_op = Some(TextOp::Push(s.to_string()));
                                    kb.modifiers.consume_after_normal_key();
                                }
                                KeyKind::Action => {
                                    #[cfg(target_os = "macos")]
                                    let spec = kb.modifiers.resolved_key(spec);
                                    let op = match spec.keycode {
                                        KEY_BACKSPACE => Some(TextOp::Backspace),
                                        KEY_ENTER => Some(TextOp::Finish),
                                        KEY_SPACE => Some(TextOp::Push(" ".into())),
                                        KEY_TAB => Some(TextOp::Push("  ".into())),
                                        _ => None,
                                    };
                                    text_op = op;
                                    kb.modifiers.consume_after_normal_key();
                                }
                                KeyKind::Function => {
                                    kb.modifiers.consume_after_normal_key();
                                }
                            }
                        } else {
                            match spec.kind {
                                KeyKind::Modifier(mk) => {
                                    kb.modifiers.on_mod_press(mk);
                                    sync_mods = Some(kb.modifiers.held_modifiers());
                                    redraw_ball = true;
                                }
                                KeyKind::CapsLock => {
                                    kb.modifiers.toggle_caps_lock();
                                    sync_mods = Some(kb.modifiers.held_modifiers());
                                    redraw_ball = true;
                                }
                                KeyKind::Alpha(_)
                                | KeyKind::Dual
                                | KeyKind::Function
                                | KeyKind::Action => {
                                    let (mods, spec) = kb.modifiers.key_press(spec);
                                    press_key = Some((mods, spec.keycode));
                                    #[cfg(target_os = "macos")]
                                    if secure_input
                                        && spec.keycode == crate::input::mac_keys::KEY_DICTATE
                                    {
                                        press_key = None;
                                    }
                                    kb.modifiers.consume_after_normal_key();
                                    if spec.repeatable && press_key.is_some() {
                                        kb.repeat_state = Some(KeyRepeatState {
                                            touch_id: id,
                                            keycode: spec.keycode,
                                            next_fire_at: now + repeat_delay,
                                        });
                                    }
                                    redraw_ball = true;
                                }
                            }
                        }
                    }
                }
                KeyboardHit::CloseBtn
                | KeyboardHit::ZoomOutBtn
                | KeyboardHit::ZoomResetBtn
                | KeyboardHit::ZoomInBtn
                | KeyboardHit::SwitchMouseBtn
                | KeyboardHit::SwitchAgentBtn
                | KeyboardHit::SwitchNineGridBtn
                | KeyboardHit::SettingsBtn
                | KeyboardHit::Background => {}
            }

            kb.touches.insert(
                id,
                KeyboardTouchPoint {
                    hit,
                    output_key: press_key.map(|(_, code)| code),
                    start_lx: lx,
                    start_ly: ly,
                    start_global_x: gx,
                    start_global_y: gy,
                    max_move: 0.0,
                },
            );
        }

        if !route_to_config_text {
            if let Some(mods) = sync_mods {
                self.input_engine.sync_vk_modifiers(mods);
            }
            if let Some((mods, keycode)) = press_key {
                self.input_engine.vk_key_down(mods, keycode);
            }
            if let Some(act) = shortcut_action {
                self.run_external_action(&act, conn);
            }
        }
        if let Some(op) = text_op {
            if self.is_settings_editing() {
                self.apply_settings_text_op(op, qh);
            } else {
                let is_finish = matches!(op, TextOp::Finish);
                let mut changed = false;
                if let Some(ag) = &mut self.agent_state {
                    if let Some(cu) = &mut ag.config_ui {
                        changed = cu.on_text_op(op, &mut self.config.agent);
                        if changed {
                            cu.saved_flash_until = Some(Instant::now() + SAVED_FLASH);
                        }
                        ag.window.needs_redraw = true;
                    }
                }
                if changed {
                    self.save_config_file();
                }
                if is_finish {
                    self.close_config_text_keyboard();
                }
            }
        }
        if redraw_ball {
            if let Some(bw) = &mut self.ball_win {
                bw.needs_redraw = true;
            }
        }
    }

    fn on_keyboard_touch_motion(
        &mut self,
        id: i32,
        lx: f64,
        ly: f64,
        conn: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        let mut new_move_pos: Option<(i32, i32)> = None;
        let mut target_resize_w: Option<f64> = None;
        let mut kw_kh: Option<(u32, u32)> = None;

        if let Some(kb) = &mut self.keyboard_state {
            let active_x = kb.window.pos.active_x;
            let active_y = kb.window.pos.active_y;
            let layout_w = kb.layout.width;
            let layout_h = kb.layout.height;
            let header_grab = kb.header_grab;
            let resize_grab = kb.resize_grab;

            let Some(pt) = kb.touches.get_mut(&id) else {
                return;
            };
            let hit = pt.hit;

            let move_dist = match hit {
                KeyboardHit::HeaderDrag => {
                    if let Some((orig_x, orig_y, _, _)) = header_grab {
                        let latch = Self::touch_latches_surface_origin(id >= 0);
                        let bx = if latch { orig_x } else { active_x };
                        let by = if latch { orig_y } else { active_y };
                        let gx = bx as f64 + lx;
                        let gy = by as f64 + ly;
                        ((gx - pt.start_global_x).powi(2) + (gy - pt.start_global_y).powi(2)).sqrt()
                    } else {
                        ((lx - pt.start_lx).powi(2) + (ly - pt.start_ly).powi(2)).sqrt()
                    }
                }
                KeyboardHit::ResizeHandle => {
                    if let Some(grab) = resize_grab {
                        let latch = Self::touch_latches_surface_origin(id >= 0);
                        let bx = if latch { grab.orig_win_x } else { active_x };
                        let by = if latch { grab.orig_win_y } else { active_y };
                        let gx = bx as f64 + lx;
                        let gy = by as f64 + ly;
                        ((gx - pt.start_global_x).powi(2) + (gy - pt.start_global_y).powi(2)).sqrt()
                    } else {
                        0.0
                    }
                }
                _ => ((lx - pt.start_lx).powi(2) + (ly - pt.start_ly).powi(2)).sqrt(),
            };
            if move_dist > pt.max_move {
                pt.max_move = move_dist;
            }

            match hit {
                KeyboardHit::HeaderDrag => {
                    if let Some((orig_x, orig_y, ox, oy)) = header_grab {
                        let (base_x, base_y) = if Self::touch_latches_surface_origin(id >= 0) {
                            (orig_x, orig_y)
                        } else {
                            (active_x, active_y)
                        };
                        let nx = (base_x as f64 + lx - ox).round() as i32;
                        let ny = (base_y as f64 + ly - oy).round() as i32;
                        new_move_pos = Some((nx, ny));
                        kw_kh = Some((layout_w, layout_h));
                    }
                }
                KeyboardHit::ResizeHandle => {
                    if let Some(grab) = resize_grab {
                        let (base_x, base_y) = if Self::touch_latches_surface_origin(id >= 0) {
                            (grab.orig_win_x, grab.orig_win_y)
                        } else {
                            (active_x, active_y)
                        };
                        let start_gx = grab.orig_win_x as f64 + grab.start_lx;
                        let start_gy = grab.orig_win_y as f64 + grab.start_ly;
                        let cur_gx = base_x as f64 + lx;
                        let cur_gy = base_y as f64 + ly;
                        let dx = cur_gx - start_gx;
                        let dy = cur_gy - start_gy;
                        let aspect = (grab.start_w as f64) / (grab.start_h as f64).max(1.0);
                        let delta_w = if dx.abs() >= (dy * aspect).abs() {
                            dx
                        } else {
                            dy * aspect
                        };
                        target_resize_w = Some((grab.start_w as f64 + delta_w).max(280.0));
                    }
                }
                _ => {}
            }
        }

        if let (Some((nx, ny)), Some((kw, kh))) = (new_move_pos, kw_kh) {
            let (cx, cy) = self.clamp_keyboard_pos(nx, ny, kw, kh);
            if let Some(kb) = &mut self.keyboard_state {
                kb.window.request_move(cx, cy, conn, qh);
            }
        }
        if let Some(tw) = target_resize_w {
            let sc_count = self.config.keyboard.shortcuts.len();
            let show_mouse_switch = self.modes.contains(ModeId::Mouse);
            let new_scale = KeyboardLayout::scale_from_target_width(
                tw,
                self.screen_w,
                self.screen_h,
                sc_count,
                show_mouse_switch,
            );
            self.apply_keyboard_scale(new_scale, false);
        }
    }

    fn on_keyboard_touch_up(&mut self, id: i32, qh: &QueueHandle<Self>) {
        self.touch_activity();
        let aux_input = self
            .keyboard_state
            .as_ref()
            .map(|kb| kb.aux_config_input)
            .unwrap_or(false);
        let route_to_config_text =
            aux_input || self.is_agent_config_editing() || self.is_settings_editing();
        let mut toggle_panel: Option<ModeId> = None;
        let mut switch_deck: Option<ModeId> = None;
        let mut should_close_keyboard = false;
        let mut scale_request: Option<f32> = None;
        let mut should_save_geom = false;
        let mut sync_mods = None;
        let mut release_key = None;
        let mut close_aux_text = false;
        let mut redraw_ball = false;
        let mut open_settings = false;

        let step = self.config.keyboard.scale_step.clamp(0.04, 0.35);
        let default_scale = self.config.keyboard.scale;

        if let Some(kb) = &mut self.keyboard_state {
            let Some(pt) = kb.touches.remove(&id) else {
                return;
            };
            if kb
                .repeat_state
                .map(|r| r.touch_id == id)
                .unwrap_or(false)
            {
                kb.repeat_state = None;
            }

            match pt.hit {
                KeyboardHit::CloseBtn => {
                    if pt.max_move < 20.0 {
                        if kb.aux_config_input {
                            close_aux_text = true;
                        } else {
                            should_close_keyboard = true;
                        }
                    }
                }
                KeyboardHit::SwitchMouseBtn => {
                    if pt.max_move < 20.0 && !kb.aux_config_input {
                        toggle_panel = Some(ModeId::Mouse);
                    }
                }
                KeyboardHit::SwitchAgentBtn => {
                    if pt.max_move < 20.0 && !kb.aux_config_input {
                        switch_deck = Some(ModeId::Agent);
                    }
                }
                KeyboardHit::SwitchNineGridBtn => {
                    if pt.max_move < 20.0 && !kb.aux_config_input {
                        switch_deck = Some(ModeId::NineGrid);
                    }
                }
                KeyboardHit::SettingsBtn => {
                    if pt.max_move < 20.0 && !kb.aux_config_input {
                        open_settings = true;
                    }
                }
                KeyboardHit::ZoomOutBtn => {
                    if pt.max_move < 20.0 && !kb.aux_config_input {
                        scale_request = Some(kb.layout.scale - step);
                    }
                }
                KeyboardHit::ZoomInBtn => {
                    if pt.max_move < 20.0 && !kb.aux_config_input {
                        scale_request = Some(kb.layout.scale + step);
                    }
                }
                KeyboardHit::ZoomResetBtn => {
                    if pt.max_move < 20.0 && !kb.aux_config_input {
                        scale_request = Some(default_scale);
                    }
                }
                KeyboardHit::HeaderDrag => {
                    kb.header_grab = None;
                    if !kb.aux_config_input {
                        should_save_geom = true;
                    }
                }
                KeyboardHit::ResizeHandle => {
                    kb.resize_grab = None;
                    kb.window.needs_redraw = true;
                    if !kb.aux_config_input {
                        let release_now = Instant::now();
                        if pt.max_move < 10.0 {
                            if kb
                                .last_resize_tap_at
                                .map(|t| release_now.duration_since(t) <= Duration::from_millis(380))
                                .unwrap_or(false)
                            {
                                kb.last_resize_tap_at = None;
                                scale_request = Some(default_scale);
                            } else {
                                kb.last_resize_tap_at = Some(release_now);
                            }
                        } else {
                            kb.last_resize_tap_at = None;
                        }
                        should_save_geom = true;
                    }
                }
                KeyboardHit::Key(k_idx) => {
                    kb.window.needs_redraw = true;
                    if let Some(spec) = KEYS_87.get(k_idx).copied() {
                        match spec.kind {
                            KeyKind::Modifier(mk) => {
                                kb.modifiers.on_mod_release(mk, Instant::now());
                                sync_mods = Some(kb.modifiers.held_modifiers());
                                redraw_ball = true;
                            }
                            KeyKind::CapsLock => {}
                            KeyKind::Alpha(_)
                            | KeyKind::Dual
                            | KeyKind::Function
                            | KeyKind::Action => {
                                if !route_to_config_text {
                                    release_key = kb.last_release(&pt);
                                }
                            }
                        }
                    }
                }
                KeyboardHit::Shortcut(_) | KeyboardHit::Background => {}
            }
        }

        if !route_to_config_text {
            if let Some(mods) = sync_mods {
                self.input_engine.sync_vk_modifiers(mods);
            }
            if let Some((mods, keycode)) = release_key {
                self.input_engine.vk_key_up(mods, keycode);
            }
        }
        if redraw_ball {
            if let Some(bw) = &mut self.ball_win {
                bw.needs_redraw = true;
            }
        }
        if should_save_geom {
            self.save_current_layout_geometry();
        }
        if let Some(desired) = scale_request {
            self.apply_keyboard_scale(desired, true);
        }
        if close_aux_text {
            if self.is_settings_editing() {
                self.finish_settings_text_edit();
            } else {
                self.finish_agent_config_text_edit();
            }
        }
        if open_settings {
            self.open_settings_window(qh);
        }
        if let Some(deck_mode) = switch_deck {
            self.switch_input_deck_mode(deck_mode, qh);
        }
        if let Some(panel) = toggle_panel {
            self.toggle_panel_in_layout(panel, qh);
        }
        if should_close_keyboard {
            self.close_single_panel(ModeId::Keyboard, qh);
        }
    }

    #[allow(dead_code)]
    fn on_keyboard_touch_cancel(&mut self) {
        if let Some(kb) = &mut self.keyboard_state {
            kb.touches.clear();
            kb.header_grab = None;
            kb.resize_grab = None;
            kb.repeat_state = None;
            kb.shortcut_flash = None;
            kb.modifiers.clear_held_on_cancel();
            kb.window.needs_redraw = true;
        }
        self.input_engine.release_all_vk_keys();
        if let Some(bw) = &mut self.ball_win {
            bw.needs_redraw = true;
        }
    }

    // ====================== 全区域可自定义 AI Agent 键盘输入处理 ======================

    fn on_agent_touch_down(
        &mut self,
        id: i32,
        lx: f64,
        ly: f64,
        conn: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        self.touch_activity();
        self.note_cursor_locator_disrupted();
        if self.radial_state.is_some() {
            self.close_radial_menu();
        }

        let external_secure = self.is_external_secure_input();
        let mut card_action: Option<String> = None;
        let mut inline_edit_card: Option<(usize, usize)> = None;
        let mut voice_down = false;
        let mut toggle_config = false;
        let mut config_hit: Option<ConfigHit> = None;
        let repeat_delay = Duration::from_millis(self.config.agent.repeat_delay_ms.max(120));

        if let Some(ag) = &mut self.agent_state {
            let raw_hit = ag.layout.hit_test(lx, ly);
            let mut hit = raw_hit;
            if (hit == AgentHit::HeaderDrag && ag.header_grab.is_some())
                || (hit == AgentHit::ResizeHandle && ag.resize_grab.is_some())
            {
                hit = AgentHit::Background;
            }
            if ag.config_ui.is_some()
                && ly > ag.layout.header_h
                && !matches!(raw_hit, AgentHit::ResizeHandle)
            {
                if let Some(cu) = &ag.config_ui {
                    let cl = ConfigUiLayout::compute(&self.config.agent, cu, &ag.layout);
                    config_hit = Some(cl.hit_test(lx, ly));
                }
                hit = AgentHit::Background;
            }
            let gx = ag.window.pos.active_x as f64 + lx;
            let gy = ag.window.pos.active_y as f64 + ly;
            let now = Instant::now();

            match hit {
                AgentHit::HeaderDrag => {
                    ag.header_grab = Some((ag.window.pos.active_x, ag.window.pos.active_y, lx, ly));
                }
                AgentHit::ResizeHandle => {
                    ag.resize_grab = Some(ResizeGrab {
                        orig_win_x: ag.window.pos.active_x,
                        orig_win_y: ag.window.pos.active_y,
                        start_lx: lx,
                        start_ly: ly,
                        start_w: ag.layout.width,
                        start_h: ag.layout.height,
                    });
                    ag.window.needs_redraw = true;
                }
                AgentHit::ScrollStrip => {
                    ag.scroll_indicator_y = Some(ly as f32);
                    ag.scroll_detent_acc = 0.0;
                    ag.window.needs_redraw = true;
                }
                AgentHit::Card(c_idx) => {
                    if ag.inline_edit_mode && ag.config_ui.is_none() {
                        inline_edit_card = Some((ag.profile_idx, c_idx));
                        ag.repeat_state = None;
                        ag.window.needs_redraw = true;
                    } else if let Some(card) = ag.layout.cards.get(c_idx) {
                        let act = card.action.clone();
                        let blocked_in_secure = (!ag.inline_edit_mode && ag.config_ui.is_none())
                            && external_secure
                            && is_action_blocked_in_secure_input(&act);
                        if blocked_in_secure {
                            ag.repeat_state = None;
                        } else {
                            ag.card_flash = Some((c_idx, now + Duration::from_millis(150)));
                            ag.window.needs_redraw = true;
                            let is_voice = matches!(act.trim(), "voice" | "voice_input");
                            if is_voice {
                                // 语音卡片采用按住说话、松开停止，与物理按键行为一致
                                ag.voice_touch_id = Some(id);
                                ag.repeat_state = None;
                                voice_down = true;
                            } else {
                                card_action = Some(act.clone());
                                if card.repeatable && !act.is_empty() {
                                    ag.repeat_state = Some(AgentRepeatState {
                                        touch_id: id,
                                        action: act,
                                        next_fire_at: now + repeat_delay,
                                    });
                                } else {
                                    ag.repeat_state = None;
                                }
                            }
                        }
                    }
                }
                AgentHit::VoiceBtn => {
                    if !(external_secure && ag.config_ui.is_none()) {
                        ag.voice_flash = Some(now + Duration::from_millis(180));
                        ag.window.needs_redraw = true;
                        ag.voice_touch_id = Some(id);
                        voice_down = true;
                    }
                }
                AgentHit::ConfigBtn => {
                    toggle_config = true;
                }
                AgentHit::ProfileTab(_)
                | AgentHit::SwitchKeyboardBtn
                | AgentHit::SwitchNineGridBtn
                | AgentHit::SwitchMouseBtn
                | AgentHit::SettingsBtn
                | AgentHit::ZoomOutBtn
                | AgentHit::ZoomResetBtn
                | AgentHit::ZoomInBtn
                | AgentHit::CloseBtn
                | AgentHit::Background => {}
            }

            ag.touches.insert(
                id,
                AgentTouchPoint {
                    hit,
                    start_lx: lx,
                    start_ly: ly,
                    last_ly: ly,
                    start_global_x: gx,
                    start_global_y: gy,
                    max_move: 0.0,
                },
            );
        }

        if let Some(ch) = config_hit {
            self.handle_agent_config_hit(ch, qh);
        }
        if voice_down {
            let hold_active = self.trigger_voice_down(conn, qh);
            if !hold_active {
                if let Some(ag) = &mut self.agent_state {
                    ag.voice_touch_id = None;
                    ag.window.needs_redraw = true;
                }
            }
        }
        if let Some((p_idx, flat_idx)) = inline_edit_card {
            let focus = self.map_flat_agent_card_to_zone(p_idx, flat_idx);
            self.open_agent_config_ui_at(focus, qh);
        }
        if toggle_config {
            let is_open = self
                .agent_state
                .as_ref()
                .and_then(|ag| ag.config_ui.as_ref())
                .is_some();
            if is_open {
                self.close_agent_config_ui(qh);
            } else if let Some(ag) = &mut self.agent_state {
                // 点击次级栏「✎ 编辑」进入所见即所得点选卡片编辑态（再点一次退出编辑态）
                ag.inline_edit_mode = !ag.inline_edit_mode;
                ag.window.needs_redraw = true;
            }
        }
        if let Some(act) = card_action {
            if !act.trim().is_empty() {
                self.run_external_action(&act, conn);
            }
        }
    }

    fn on_agent_touch_motion(
        &mut self,
        id: i32,
        lx: f64,
        ly: f64,
        conn: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        let mut new_move_pos: Option<(i32, i32, u32, u32)> = None;
        let mut target_resize_w: Option<f64> = None;
        let mut wheel_dy: Option<f64> = None;
        let mut discrete_keys: Vec<u32> = Vec::new();

        let natural = self.config.agent.scroll_strip.natural_scroll;
        let sp = self.config.agent.scroll_strip.scroll_speed.clamp(0.2, 5.0);

        if let Some(ag) = &mut self.agent_state {
            let active_x = ag.window.pos.active_x;
            let active_y = ag.window.pos.active_y;
            let layout_w = ag.layout.width;
            let layout_h = ag.layout.height;
            let scroll_mode = ag.layout.scroll_mode;
            let header_grab = ag.header_grab;
            let resize_grab = ag.resize_grab;

            let Some(pt) = ag.touches.get_mut(&id) else {
                return;
            };
            let hit = pt.hit;
            let dy = ly - pt.last_ly;
            pt.last_ly = ly;

            let move_dist = match hit {
                AgentHit::HeaderDrag => {
                    if let Some((orig_x, orig_y, _, _)) = header_grab {
                        let latch = Self::touch_latches_surface_origin(id >= 0);
                        let bx = if latch { orig_x } else { active_x };
                        let by = if latch { orig_y } else { active_y };
                        ((bx as f64 + lx - pt.start_global_x).powi(2)
                            + (by as f64 + ly - pt.start_global_y).powi(2))
                        .sqrt()
                    } else {
                        ((lx - pt.start_lx).powi(2) + (ly - pt.start_ly).powi(2)).sqrt()
                    }
                }
                AgentHit::ResizeHandle => {
                    if let Some(grab) = resize_grab {
                        let latch = Self::touch_latches_surface_origin(id >= 0);
                        let bx = if latch { grab.orig_win_x } else { active_x };
                        let by = if latch { grab.orig_win_y } else { active_y };
                        ((bx as f64 + lx - pt.start_global_x).powi(2)
                            + (by as f64 + ly - pt.start_global_y).powi(2))
                        .sqrt()
                    } else {
                        0.0
                    }
                }
                _ => ((lx - pt.start_lx).powi(2) + (ly - pt.start_ly).powi(2)).sqrt(),
            };
            if move_dist > pt.max_move {
                pt.max_move = move_dist;
            }

            match hit {
                AgentHit::HeaderDrag => {
                    if let Some((orig_x, orig_y, ox, oy)) = header_grab {
                        let (bx, by) = if Self::touch_latches_surface_origin(id >= 0) {
                            (orig_x, orig_y)
                        } else {
                            (active_x, active_y)
                        };
                        let nx = (bx as f64 + lx - ox).round() as i32;
                        let ny = (by as f64 + ly - oy).round() as i32;
                        new_move_pos = Some((nx, ny, layout_w, layout_h));
                    }
                }
                AgentHit::ResizeHandle => {
                    if let Some(grab) = resize_grab {
                        let (bx, by) = if Self::touch_latches_surface_origin(id >= 0) {
                            (grab.orig_win_x, grab.orig_win_y)
                        } else {
                            (active_x, active_y)
                        };
                        let dx = (bx as f64 + lx) - (grab.orig_win_x as f64 + grab.start_lx);
                        let dy_g = (by as f64 + ly) - (grab.orig_win_y as f64 + grab.start_ly);
                        let aspect = (grab.start_w as f64) / (grab.start_h as f64).max(1.0);
                        let delta_w = if dx.abs() >= (dy_g * aspect).abs() {
                            dx
                        } else {
                            dy_g * aspect
                        };
                        target_resize_w = Some((grab.start_w as f64 + delta_w).max(260.0));
                    }
                }
                AgentHit::ScrollStrip => {
                    ag.scroll_indicator_y = Some(ly as f32);
                    ag.window.needs_redraw = true;
                    match scroll_mode {
                        ScrollStripMode::Wheel => {
                            let sign = if natural { -1.0 } else { 1.0 };
                            wheel_dy = Some(dy * sign * sp * 1.45);
                        }
                        ScrollStripMode::UpDown => {
                            ag.scroll_detent_acc += dy * sp;
                            let step_px = 18.0;
                            while ag.scroll_detent_acc >= step_px {
                                ag.scroll_detent_acc -= step_px;
                                discrete_keys.push(KEY_DOWN);
                            }
                            while ag.scroll_detent_acc <= -step_px {
                                ag.scroll_detent_acc += step_px;
                                discrete_keys.push(KEY_UP);
                            }
                        }
                        ScrollStripMode::Page => {
                            ag.scroll_detent_acc += dy * sp;
                            let step_px = 34.0;
                            while ag.scroll_detent_acc >= step_px {
                                ag.scroll_detent_acc -= step_px;
                                discrete_keys.push(KEY_PAGEDOWN);
                            }
                            while ag.scroll_detent_acc <= -step_px {
                                ag.scroll_detent_acc += step_px;
                                discrete_keys.push(KEY_PAGEUP);
                            }
                        }
                    }
                }
                _ => {}
            }
        }

        if let Some((nx, ny, aw, ah)) = new_move_pos {
            let (cx, cy) = self.clamp_keyboard_pos(nx, ny, aw, ah);
            if let Some(ag) = &mut self.agent_state {
                ag.window.request_move(cx, cy, conn, qh);
            }
        }
        if let Some(tw) = target_resize_w {
            let new_scale = AgentPadLayout::scale_from_target_width(
                &self.config.agent,
                tw,
                self.screen_w,
                self.screen_h,
            );
            self.apply_agent_scale(new_scale, false);
        }
        if let Some(sdy) = wheel_dy {
            self.input_engine.scroll(0.0, sdy);
        }
        for kc in discrete_keys {
            self.input_engine.send_key_chord(conn, 0, kc);
        }
    }

    fn on_agent_touch_up(&mut self, id: i32, conn: &Connection, qh: &QueueHandle<Self>) {
        self.touch_activity();
        let mut toggle_panel: Option<ModeId> = None;
        let mut switch_deck: Option<ModeId> = None;
        let mut should_close_agent = false;
        let mut target_profile: Option<usize> = None;
        let mut scale_request: Option<f32> = None;
        let mut should_save_geom = false;
        let mut stop_wheel = false;
        let mut voice_up = false;
        let mut open_settings = false;

        let step = self.config.agent.scale_step.clamp(0.04, 0.35);
        let default_scale = self.config.agent.scale;

        if let Some(ag) = &mut self.agent_state {
            let Some(pt) = ag.touches.remove(&id) else {
                return;
            };
            if ag
                .repeat_state
                .as_ref()
                .map(|r| r.touch_id == id)
                .unwrap_or(false)
            {
                ag.repeat_state = None;
            }
            if ag.voice_touch_id == Some(id) {
                voice_up = true;
            }

            match pt.hit {
                AgentHit::CloseBtn => {
                    if pt.max_move < 20.0 {
                        should_close_agent = true;
                    }
                }
                AgentHit::SwitchKeyboardBtn => {
                    if pt.max_move < 20.0 {
                        switch_deck = Some(ModeId::Keyboard);
                    }
                }
                AgentHit::SwitchNineGridBtn => {
                    if pt.max_move < 20.0 {
                        switch_deck = Some(ModeId::NineGrid);
                    }
                }
                AgentHit::SwitchMouseBtn => {
                    if pt.max_move < 20.0 {
                        toggle_panel = Some(ModeId::Mouse);
                    }
                }
                AgentHit::SettingsBtn => {
                    if pt.max_move < 20.0 {
                        open_settings = true;
                    }
                }
                AgentHit::ProfileTab(p_idx) => {
                    if pt.max_move < 20.0 {
                        target_profile = Some(p_idx);
                    }
                }
                AgentHit::ZoomOutBtn => {
                    if pt.max_move < 20.0 {
                        scale_request = Some(ag.layout.scale - step);
                    }
                }
                AgentHit::ZoomInBtn => {
                    if pt.max_move < 20.0 {
                        scale_request = Some(ag.layout.scale + step);
                    }
                }
                AgentHit::ZoomResetBtn => {
                    if pt.max_move < 20.0 {
                        scale_request = Some(default_scale);
                    }
                }
                AgentHit::HeaderDrag => {
                    ag.header_grab = None;
                    should_save_geom = true;
                }
                AgentHit::ResizeHandle => {
                    ag.resize_grab = None;
                    ag.window.needs_redraw = true;
                    let release_now = Instant::now();
                    if pt.max_move < 10.0 {
                        if ag
                            .last_resize_tap_at
                            .map(|t| release_now.duration_since(t) <= Duration::from_millis(380))
                            .unwrap_or(false)
                        {
                            ag.last_resize_tap_at = None;
                            scale_request = Some(default_scale);
                        } else {
                            ag.last_resize_tap_at = Some(release_now);
                        }
                    } else {
                        ag.last_resize_tap_at = None;
                    }
                    should_save_geom = true;
                }
                AgentHit::ScrollStrip => {
                    ag.scroll_indicator_y = None;
                    ag.scroll_detent_acc = 0.0;
                    ag.window.needs_redraw = true;
                    if ag.layout.scroll_mode == ScrollStripMode::Wheel {
                        stop_wheel = true;
                    }
                }
                AgentHit::Card(_) => {
                    ag.window.needs_redraw = true;
                }
                AgentHit::VoiceBtn | AgentHit::ConfigBtn | AgentHit::Background => {}
            }
        }

        if voice_up {
            self.release_agent_voice(Some(conn));
        }
        if stop_wheel {
            self.input_engine.scroll_stop();
        }
        if let Some(p_idx) = target_profile {
            self.switch_agent_profile(p_idx);
        }
        if should_save_geom {
            self.save_current_layout_geometry();
        }
        if let Some(desired) = scale_request {
            self.apply_agent_scale(desired, true);
        }
        if open_settings {
            self.open_settings_window(qh);
        }
        if let Some(deck_mode) = switch_deck {
            if self.is_aux_keyboard() && deck_mode == ModeId::Keyboard {
                self.finish_agent_config_text_edit();
            }
            self.switch_input_deck_mode(deck_mode, qh);
        }
        if let Some(panel) = toggle_panel {
            if self.is_aux_keyboard() && panel == ModeId::Keyboard {
                self.finish_agent_config_text_edit();
            }
            self.toggle_panel_in_layout(panel, qh);
        }
        if should_close_agent {
            if self
                .agent_state
                .as_ref()
                .and_then(|ag| ag.config_ui.as_ref())
                .is_some()
            {
                self.finish_agent_config_text_edit();
            }
            self.close_single_panel(ModeId::Agent, qh);
        }
    }

    #[allow(dead_code)]
    fn on_agent_touch_cancel(&mut self, conn: &Connection) {
        self.release_agent_voice(Some(conn));
        if let Some(ag) = &mut self.agent_state {
            ag.touches.clear();
            ag.header_grab = None;
            ag.resize_grab = None;
            ag.repeat_state = None;
            ag.card_flash = None;
            ag.scroll_indicator_y = None;
            ag.scroll_detent_acc = 0.0;
            ag.window.needs_redraw = true;
        }
        self.input_engine.release_all_vk_keys();
    }

    #[allow(dead_code)]
    fn update_logical_screen_size(&mut self) {
        let s = self.output_scale.max(1) as u32;
        if self.output_phys_w > 0 && self.output_phys_h > 0 {
            self.screen_w = (self.output_phys_w / s).max(320);
            self.screen_h = (self.output_phys_h / s).max(240);
        }
    }

    // ====================== 智能情境感应与灵动卫星胶囊栏 ======================

    fn current_ball_rect(&self) -> (i32, i32, u32) {
        let bsize = self.ball_surface_size();
        if let Some(bw) = &self.ball_win {
            let (x, y) = (bw.pos.target_x, bw.pos.target_y);
            #[cfg(target_os = "macos")]
            let (x, y) = self.mac_ball_position(x, y);
            (x, y, bsize)
        } else {
            (self.screen_w as i32 - bsize as i32 - 40, self.screen_h as i32 / 2, bsize)
        }
    }

    fn has_active_pointer_gesture(&self) -> bool {
        if !matches!(self.ball_gesture, BallGesture::Idle) {
            return true;
        }
        #[cfg(target_os = "macos")]
        if self.mac_pointer_grab.is_some() || !self.mac_direct_touches.is_empty() {
            return true;
        }
        #[cfg(target_os = "linux")]
        if self.pointer_left_down {
            return true;
        }
        false
    }

    fn recheck_secure_input_after_internal_edit(&mut self, qh: Option<&QueueHandle<Self>>) {
        let incoming = self.context_engine.last_snapshot.is_secure_input;
        #[cfg(target_os = "macos")]
        {
            let fallback_qh = crate::macos::PlatformQh::new();
            let qh_ref = qh.unwrap_or(&fallback_qh);
            self.sync_secure_input_transition(incoming, None, Some(qh_ref));
        }
        #[cfg(not(target_os = "macos"))]
        {
            self.sync_secure_input_transition(incoming, None, qh);
        }
    }

    fn sync_secure_input_transition(
        &mut self,
        incoming_secure: bool,
        conn: Option<&Connection>,
        qh: Option<&QueueHandle<Self>>,
    ) {
        if self.is_internal_text_editing() {
            if let Some(eng) = &mut self.t9_engine {
                eng.suppress_user_dict_learning = false;
            }
            if !incoming_secure {
                self.secure_input_active = false;
                self.secure_auto_switched_from_nine_grid = false;
            }
            return;
        }

        if let Some(eng) = &mut self.t9_engine {
            eng.suppress_user_dict_learning = incoming_secure;
        }

        if !self.secure_input_active && incoming_secure {
            self.secure_input_active = true;
            if self.context_engine.last_snapshot.touch_select_armed {
                self.disarm_touch_select();
            }
            self.abort_active_voice_recording(conn);
            if let Some(ag) = &mut self.agent_state {
                if ag
                    .repeat_state
                    .as_ref()
                    .is_some_and(|r| is_action_blocked_in_secure_input(&r.action))
                {
                    ag.repeat_state = None;
                }
            }
            if let Some(eng) = &mut self.t9_engine {
                eng.suppress_user_dict_learning = true;
                eng.clear_composition();
            }
            if let Some(ng) = &mut self.nine_grid_state {
                ng.gesture.reset();
                ng.touches.clear();
                ng.window.needs_redraw = true;
            }

            if self.is_panel_open(ModeId::NineGrid) {
                let mut next_panels = self.open_panels();
                next_panels.retain(|&m| m != ModeId::NineGrid);
                if !next_panels.contains(&ModeId::Keyboard) {
                    next_panels.push(ModeId::Keyboard);
                }
                let next_panels = canonical_panels(&next_panels);

                if let Some((nx, ny)) = self
                    .nine_grid_state
                    .as_ref()
                    .map(|ng| (ng.window.pos.target_x, ng.window.pos.target_y))
                {
                    let kb_base_scale = self.configured_base_scale(ModeId::Keyboard);
                    let entry = self
                        .persist
                        .layouts
                        .entry(canonical_layout_key(&next_panels))
                        .or_default();
                    if entry.get(ModeId::Keyboard).is_none() {
                        entry.set(
                            ModeId::Keyboard,
                            PanelPlacement {
                                x: nx,
                                y: ny,
                                scale: kb_base_scale,
                            },
                        );
                    }
                }

                if let Some(qh_ref) = qh {
                    self.apply_ephemeral_secure_panel_switch(&next_panels, qh_ref);
                    self.secure_auto_switched_from_nine_grid = true;
                }
            } else {
                self.secure_auto_switched_from_nine_grid = false;
            }
        } else if self.secure_input_active && !incoming_secure {
            self.secure_input_active = false;
            if self.secure_auto_switched_from_nine_grid {
                self.secure_auto_switched_from_nine_grid = false;
                if self.is_panel_open(ModeId::Keyboard) && self.modes.contains(ModeId::NineGrid) {
                    let mut next_panels = self.open_panels();
                    next_panels.retain(|&m| m != ModeId::Keyboard);
                    if !next_panels.contains(&ModeId::NineGrid) {
                        next_panels.push(ModeId::NineGrid);
                    }
                    let next_panels = canonical_panels(&next_panels);
                    if let Some(qh_ref) = qh {
                        self.apply_ephemeral_secure_panel_switch(&next_panels, qh_ref);
                    }
                }
            }
        }
    }

    #[allow(dead_code)]
    pub fn ingest_context_snapshot(&mut self, snap: ContextSnapshot) -> bool {
        #[cfg(target_os = "macos")]
        {
            let qh = crate::macos::PlatformQh::new();
            self.ingest_context_snapshot_with_qh(snap, Some(&qh))
        }
        #[cfg(not(target_os = "macos"))]
        {
            self.ingest_context_snapshot_with_qh(snap, None)
        }
    }

    fn ingest_context_snapshot_with_qh(
        &mut self,
        snap: ContextSnapshot,
        qh: Option<&QueueHandle<Self>>,
    ) -> bool {
        // 当前台应用未切换但本次 AX 查询因目标主线程/渲染进程繁忙触发 60ms 超时（kAXErrorCannotComplete）时，
        // 保持既有稳态圆环与密码框自动切换键盘不闪烁跳切，并安排一次低频重试；连续 3 次仍超时则自动收敛落定。
        if snap.ax_busy_timeout
            && !snap.is_secure_input
            && snap.ax_trusted
            && snap.front_pid > 0
            && snap.front_pid == self.context_engine.last_snapshot.front_pid
            && self.ax_busy_consecutive_timeouts < 3
        {
            self.ax_busy_consecutive_timeouts += 1;
            self.pending_context_refresh_at =
                Some(Instant::now() + Duration::from_millis(220));
            return false;
        }
        self.ax_busy_consecutive_timeouts = 0;
        self.sync_secure_input_transition(snap.is_secure_input, None, qh);
        let kb_open = self.is_panel_open(ModeId::Keyboard);
        self.context_engine
            .evaluate(snap, &self.config.smart_context, kb_open, Instant::now());
        if self.context_engine.ring.is_some()
            && (self.config.smart_context.normalized_trigger_mode() != "calm"
                || self.context_engine.immediate_shield)
        {
            self.quick_ring_open = false;
        }
        true
    }

    pub fn refresh_platform_context(&mut self, qh: &QueueHandle<Self>) {
        if self.has_active_pointer_gesture() {
            self.pending_context_refresh_at =
                Some(Instant::now() + Duration::from_millis(70));
            return;
        }
        let snap = poll_platform_context();
        if self.ingest_context_snapshot_with_qh(snap, Some(qh)) {
            self.sync_context_ui(qh);
        }
    }

    pub fn reevaluate_cached_context(&mut self, qh: &QueueHandle<Self>) {
        let snap = self.context_engine.last_snapshot.clone();
        let kb_open = self.is_panel_open(ModeId::Keyboard);
        self.context_engine
            .evaluate(snap, &self.config.smart_context, kb_open, Instant::now());
        if self.context_engine.ring.is_some()
            && (self.config.smart_context.normalized_trigger_mode() != "calm"
                || self.context_engine.immediate_shield)
        {
            self.quick_ring_open = false;
        }
        self.sync_context_ui(qh);
    }

    fn reposition_context_bar_for_ball(&mut self, ball_x: i32, ball_y: i32, _qh: &QueueHandle<Self>) {
        if !self.quick_ring_open
            && self
                .config
                .smart_context
                .position_mode
                .eq_ignore_ascii_case("cursor")
        {
            return;
        }
        let bsize = self.ball_surface_size();
        #[cfg(target_os = "macos")]
        let (ball_x, ball_y) = self.mac_ball_position(ball_x, ball_y);
        let pos_mode = if self.quick_ring_open {
            "ball"
        } else {
            self.config.smart_context.position_mode.as_str()
        };
        let sel_bounds = self
            .context_engine
            .last_snapshot
            .selection_bounds
            .map(|b| (b.start_x, b.start_mid_y, b.end_x, b.end_mid_y));

        if let Some(cb) = &mut self.context_bar_state {
            let layout = if cb.layout.is_ring() {
                ContextOverlayLayout::Ring(ContextRingLayout::compute(
                    &cb.model,
                    self.config.smart_context.scale,
                    self.screen_w,
                    self.screen_h,
                    (ball_x, ball_y, bsize),
                    pos_mode,
                ))
            } else {
                ContextOverlayLayout::PillBar(ContextPillBarLayout::compute(
                    &cb.model,
                    self.config.smart_context.scale,
                    self.screen_w,
                    self.screen_h,
                    (ball_x, ball_y, bsize),
                    sel_bounds,
                    &self.font,
                ))
            };
            let shape_changed = cb.layout.shape_changed(&layout);
            let (sx, sy, sw, sh) = layout.surf_rect();
            cb.window.request_resize_and_move(sw, sh, sx, sy);
            if shape_changed {
                cb.window.needs_redraw = true;
            }
            cb.layout = layout;
        }
    }

    fn resolve_active_context_overlay(&self) -> Option<(ContextRingModel, &str, bool)> {
        let trig_mode = self.config.smart_context.normalized_trigger_mode();
        if !self.ball_hidden
            && self.context_engine.ring.is_some()
            && (trig_mode == "auto" || self.context_engine.immediate_shield)
        {
            // 模式 C ("auto") 或高优先级安全护盾（4 秒撤销删除 / 需授权）：自动弹出情境圆环
            let model = self.context_engine.ring.clone().unwrap();
            Some((model, self.config.smart_context.position_mode.as_str(), false))
        } else if !self.ball_hidden
            && self.context_engine.ring.is_some()
            && trig_mode == "pill"
            && !self.quick_ring_open
        {
            // 模式 B ("pill")：自动在选区或点击旁浮现轻量横向 PopClip 毛玻璃胶囊条
            let model = self.context_engine.ring.clone().unwrap();
            Some((model, self.config.smart_context.position_mode.as_str(), true))
        } else if self.quick_ring_open {
            // 用户主动单击悬浮球（或小白条悬停呼出 quick_ring）：
            // 若当前存在感知情境（如 "calm" 静默微标态下点球），优先围绕浮球展开该情境圆环；否则展开全局融合圆环
            let mut model = if !self.ball_hidden && self.context_engine.ring.is_some() {
                self.context_engine.ring.clone().unwrap()
            } else {
                let panels_open = self.has_any_open_panel();
                self.context_engine.build_unified_global_ring_model(
                    &self.config.smart_context,
                    &self.config.radial.items,
                    panels_open,
                )
            };
            if let Some(anchor) = self.quick_ring_anchor {
                model.anchor_click = Some(anchor);
                Some((model, "cursor", false))
            } else {
                Some((model, "ball", false))
            }
        } else {
            // 模式 A ("calm" 默认待命态)：仅在浮球本体显示微标与柔光，不自动弹大圆环干扰视线
            None
        }
    }

    pub fn sync_context_ui(&mut self, qh: &QueueHandle<Self>) {
        if !self.quick_ring_open {
            self.quick_ring_anchor = None;
        }
        let effective_orb_vis = if self.quick_ring_open && self.context_engine.ring.is_none() {
            BallOrbVisual {
                center_icon: Some('✦'),
                tint: Some(ContextThemeTint::Content),
                badge_text: None,
                badge_clickable_to_expand: false,
            }
        } else {
            self.context_engine.orb_visual.clone()
        };
        let next_ball_vis = (
            effective_orb_vis,
            self.context_engine.last_snapshot.touch_select_armed,
        );
        if self.last_context_ball_visual.as_ref() != Some(&next_ball_vis) {
            self.last_context_ball_visual = Some(next_ball_vis);
            if let Some(bw) = &mut self.ball_win {
                bw.needs_redraw = true;
            }
        }
        if self.ball_hidden && !self.quick_ring_open {
            self.dismiss_context_bar();
            self.selection_handles_state = None;
            return;
        }

        if !self.ball_hidden {
            self.sync_selection_handles(qh);
        }

        // 当长按/右键全局快捷轮盘处于展开态时，隐藏智能感应环/胶囊以避免任何界面重叠
        if self.radial_state.is_some() {
            self.dismiss_context_bar();
            return;
        }

        let trig_mode = self.config.smart_context.normalized_trigger_mode();
        if !self.ball_hidden
            && self.context_engine.ring.is_some()
            && (trig_mode == "auto" || self.context_engine.immediate_shield)
        {
            self.quick_ring_open = false;
            self.quick_ring_anchor = None;
        }
        let active_overlay = self.resolve_active_context_overlay();

        if let Some((model, pos_mode, use_pill_bar)) = active_overlay {
            let ball_rect = self.current_ball_rect();
            let layout = if use_pill_bar {
                let sel_bounds = self
                    .context_engine
                    .last_snapshot
                    .selection_bounds
                    .map(|b| (b.start_x, b.start_mid_y, b.end_x, b.end_mid_y));
                ContextOverlayLayout::PillBar(ContextPillBarLayout::compute(
                    &model,
                    self.config.smart_context.scale,
                    self.screen_w,
                    self.screen_h,
                    ball_rect,
                    sel_bounds,
                    &self.font,
                ))
            } else {
                ContextOverlayLayout::Ring(ContextRingLayout::compute(
                    &model,
                    self.config.smart_context.scale,
                    self.screen_w,
                    self.screen_h,
                    ball_rect,
                    pos_mode,
                ))
            };
            let (sx, sy, sw, sh) = layout.surf_rect();

            if let Some(cb) = &mut self.context_bar_state {
                let (_, _, old_w, old_h) = cb.layout.surf_rect();
                let model_changed = cb.model != model;
                let geom_changed = old_w != sw
                    || old_h != sh
                    || cb.window.pos.target_x != sx
                    || cb.window.pos.target_y != sy;
                let shape_changed = cb.layout.shape_changed(&layout);
                cb.model = model;
                if geom_changed {
                    cb.window.request_resize_and_move(sw, sh, sx, sy);
                }
                cb.layout = layout;
                if model_changed || geom_changed || shape_changed {
                    cb.pressed_idx = None;
                    cb.hovered_idx = None;
                    cb.window.needs_redraw = true;
                }
            } else if let Some(win) = self.create_overlay_window(
                SurfaceRole::ContextBar,
                "gesturegear-context-ring",
                qh,
                sx,
                sy,
                sw,
                sh,
            ) {
                self.context_bar_state = Some(ContextBarState {
                    window: win,
                    layout,
                    model,
                    touches: HashMap::new(),
                    hovered_idx: None,
                    pressed_idx: None,
                    flash: None,
                    voice_touch_id: None,
                });
            }
        } else {
            self.dismiss_context_bar();
        }
    }

    fn on_context_bar_touch_down(
        &mut self,
        id: i32,
        lx: f64,
        ly: f64,
        conn: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        self.touch_activity();
        if self.radial_state.is_some() {
            self.close_radial_menu();
        }
        let mut voice_down = false;
        if let Some(cb) = &mut self.context_bar_state {
            let hit = cb.layout.hit_test(lx, ly);
            if let RadialHit::Sector(idx) = hit {
                cb.pressed_idx = Some(idx);
                cb.window.needs_redraw = true;
                if let Some(it) = cb.model.items.get(idx) {
                    if matches!(it.action.as_str(), "voice" | "voice_input") {
                        cb.voice_touch_id = Some(id);
                        voice_down = true;
                    }
                }
            }
            cb.touches.insert(
                id,
                ContextBarTouchPoint {
                    hit,
                    start_lx: lx,
                    start_ly: ly,
                    max_move: 0.0,
                },
            );
        }
        if voice_down {
            let hold_active = self.trigger_voice_down(conn, qh);
            if !hold_active {
                if let Some(cb) = &mut self.context_bar_state {
                    cb.voice_touch_id = None;
                    cb.window.needs_redraw = true;
                }
            }
        }
    }

    fn on_context_bar_touch_motion(&mut self, id: i32, lx: f64, ly: f64) {
        if let Some(cb) = &mut self.context_bar_state {
            let Some(pt) = cb.touches.get_mut(&id) else {
                return;
            };
            let dist = ((lx - pt.start_lx).powi(2) + (ly - pt.start_ly).powi(2)).sqrt();
            if dist > pt.max_move {
                pt.max_move = dist;
            }
            // 允许在扇区内微滑或滑向其他扇区实时预览（非语音按住态）
            if cb.voice_touch_id.is_none() {
                let cur_hit = cb.layout.hit_test(lx, ly);
                let next_idx = match cur_hit {
                    RadialHit::Sector(idx) => Some(idx),
                    RadialHit::Center | RadialHit::Outside => None,
                };
                if cb.pressed_idx != next_idx {
                    cb.pressed_idx = next_idx;
                    cb.window.needs_redraw = true;
                }
                pt.hit = cur_hit;
            }
        }
    }

    fn on_context_bar_touch_up(&mut self, id: i32, conn: &Connection, qh: &QueueHandle<Self>) {
        self.touch_activity();
        let mut trigger_action: Option<String> = None;
        let mut collapse_ring = false;
        let mut release_voice = false;

        if let Some(cb) = &mut self.context_bar_state {
            let Some(pt) = cb.touches.remove(&id) else {
                return;
            };
            if cb.voice_touch_id == Some(id) {
                cb.voice_touch_id = None;
                release_voice = true;
            }
            cb.pressed_idx = None;
            cb.window.needs_redraw = true;

            match pt.hit {
                RadialHit::Sector(idx) => {
                    if let Some(it) = cb.model.items.get(idx) {
                        if !matches!(it.action.as_str(), "voice" | "voice_input") {
                            cb.flash = Some((idx, Instant::now() + Duration::from_millis(140)));
                            trigger_action = Some(it.action.clone());
                        }
                    }
                }
                RadialHit::Center if pt.max_move < 20.0 => {
                    collapse_ring = true;
                }
                _ => {}
            }
        }

        if release_voice {
            release_voice_key(&mut self.input_engine, Some(conn));
        }
        if collapse_ring {
            let is_double_tap = self
                .last_ball_tap_at
                .map(|t| Instant::now().duration_since(t) <= Duration::from_millis(320))
                .unwrap_or(false);
            self.last_ball_tap_at = None;
            if is_double_tap {
                self.quick_ring_open = false;
                self.toggle_last_panel_layout(qh);
                self.reevaluate_cached_context(qh);
            } else if self.quick_ring_open {
                self.quick_ring_open = false;
                self.sync_context_ui(qh);
            } else {
                self.context_engine.collapse_ring();
                self.reevaluate_cached_context(qh);
            }
        } else if let Some(act) = trigger_action {
            self.execute_context_action(&act, conn, qh);
        }
    }

    #[allow(dead_code)]
    fn on_context_bar_touch_cancel(&mut self, conn: &Connection) {
        let mut had_voice = false;
        if let Some(cb) = &mut self.context_bar_state {
            had_voice = cb.voice_touch_id.take().is_some();
            cb.touches.clear();
            cb.pressed_idx = None;
            cb.hovered_idx = None;
            cb.window.needs_redraw = true;
        }
        if had_voice {
            release_voice_key(&mut self.input_engine, Some(conn));
        }
    }

    fn disable_finder_multiselect_if_active(&mut self) {
        #[cfg(target_os = "macos")]
        unsafe {
            if crate::macos::gg_macos_get_finder_multiselect() {
                crate::macos::gg_macos_set_finder_multiselect(false);
            }
        }
        self.context_engine.last_snapshot.multiselect_active = false;
    }

    fn execute_context_action(
        &mut self,
        action: &str,
        conn: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        let act = action.trim();
        let was_quick_ring = std::mem::replace(&mut self.quick_ring_open, false);
        self.last_ball_tap_at = None;
        if act != "ctx:touch_select" && self.context_engine.last_snapshot.touch_select_armed {
            #[cfg(target_os = "macos")]
            unsafe {
                crate::macos::gg_macos_set_touch_select_armed(false);
            }
            self.context_engine.last_snapshot.touch_select_armed = false;
        }
        match act {
            "ctx:collapse" => {
                self.disarm_touch_select();
                self.context_engine.collapse_ring();
                self.reevaluate_cached_context(qh);
            }
            "ctx:toggle_last_panel" => {
                self.toggle_last_panel_layout(qh);
                self.reevaluate_cached_context(qh);
            }
            "ctx:expand_desktop" => {
                self.context_engine.desktop_expanded = true;
                self.context_engine.manual_collapsed = false;
                if was_quick_ring && self.config.smart_context.normalized_trigger_mode() == "calm" {
                    self.quick_ring_open = true;
                }
                self.reevaluate_cached_context(qh);
            }
            "layouts" | "layout_picker" => {
                self.sync_context_ui(qh);
                self.open_layout_picker(qh);
            }
            "settings" | "setting" | "preferences" | "config" => {
                self.sync_context_ui(qh);
                self.open_settings_window(qh);
            }
            "mission_control"
            | "window_switcher"
            | "ctx:window_switcher"
            | "ctx:window_list" => {
                self.context_engine.window_mode_latched = false;
                self.reevaluate_cached_context(qh);
                self.trigger_mission_control();
            }
            "app_expose" | "ctx:app_expose" => {
                self.context_engine.window_mode_latched = false;
                self.reevaluate_cached_context(qh);
                self.trigger_app_expose();
            }
            "ctx:touch_select" => {
                let next_armed = !self.context_engine.last_snapshot.touch_select_armed;
                #[cfg(target_os = "macos")]
                unsafe {
                    crate::macos::gg_macos_set_touch_select_armed(next_armed);
                }
                self.context_engine.last_snapshot.touch_select_armed = next_armed;
                self.reevaluate_cached_context(qh);
            }
            "ctx:open_ax_settings" => {
                #[cfg(target_os = "macos")]
                unsafe {
                    crate::macos::gg_macos_open_accessibility_settings();
                }
                self.last_ax_recheck = Instant::now();
                self.pending_context_refresh_at =
                    Some(Instant::now() + Duration::from_millis(900));
            }
            "ctx:recheck_ax" => {
                self.last_ax_recheck = Instant::now();
                self.refresh_platform_context(qh);
            }
            "ctx:flip_window" => {
                self.context_engine.flip_to_window_mode();
                if was_quick_ring && self.config.smart_context.normalized_trigger_mode() == "calm" {
                    self.quick_ring_open = true;
                }
                self.reevaluate_cached_context(qh);
            }
            "ctx:back_content" => {
                self.context_engine.back_to_content_mode();
                if was_quick_ring && self.config.smart_context.normalized_trigger_mode() == "calm" {
                    self.quick_ring_open = true;
                }
                self.reevaluate_cached_context(qh);
            }
            "ctx:toggle_multiselect" => {
                #[cfg(target_os = "macos")]
                {
                    let next = !unsafe { crate::macos::gg_macos_get_finder_multiselect() };
                    unsafe {
                        crate::macos::gg_macos_set_finder_multiselect(next);
                    }
                    self.context_engine.last_snapshot.multiselect_active = next;
                }
                if was_quick_ring && self.config.smart_context.normalized_trigger_mode() == "calm" {
                    self.quick_ring_open = true;
                }
                self.reevaluate_cached_context(qh);
            }
            "ctx:finder_delete" => {
                self.disable_finder_multiselect_if_active();
                #[cfg(target_os = "macos")]
                {
                    self.input_engine
                        .send_key_chord(conn, MOD_SUPER, KEY_BACKSPACE);
                }
                self.context_engine
                    .arm_undo_delete_shield(Duration::from_millis(4200));
                self.reevaluate_cached_context(qh);
                self.pending_context_refresh_at =
                    Some(Instant::now() + Duration::from_millis(120));
            }
            "ctx:undo_delete" => {
                self.context_engine.clear_undo_delete_shield();
                self.run_external_action("undo", conn);
                self.pending_context_refresh_at =
                    Some(Instant::now() + Duration::from_millis(95));
                self.reevaluate_cached_context(qh);
            }
            "ctx:dismiss_undo" => {
                self.context_engine.clear_undo_delete_shield();
                self.refresh_platform_context(qh);
            }
            "ctx:finder_compress" => {
                self.disable_finder_multiselect_if_active();
                let paths = self.context_engine.last_snapshot.selected_paths.clone();
                spawn_compress_paths_to_zip(paths);
                self.pending_context_refresh_at =
                    Some(Instant::now() + Duration::from_millis(380));
                self.reevaluate_cached_context(qh);
            }
            "ctx:finder_eject" => {
                self.disable_finder_multiselect_if_active();
                self.run_external_action("key:CMD+E", conn);
                self.pending_context_refresh_at =
                    Some(Instant::now() + Duration::from_millis(260));
            }
            "ctx:copy_path" => {
                let snap = &self.context_engine.last_snapshot;
                let text = if !snap.selected_paths.is_empty() {
                    snap.selected_paths.join("\n")
                } else {
                    snap.current_dir.clone()
                };
                if !text.is_empty() {
                    #[cfg(target_os = "macos")]
                    unsafe {
                        let bytes = text.as_bytes();
                        crate::macos::gg_macos_clipboard_set_plain_utf8(
                            bytes.as_ptr(),
                            bytes.len(),
                        );
                    }
                }
            }
            "ctx:open_terminal" => {
                if let Some(dir) = resolve_finder_target_dir(&self.context_engine.last_snapshot) {
                    spawn_terminal_at_dir(&dir);
                }
            }
            "ctx:web_search" => {
                let txt = self.context_engine.last_snapshot.selected_text.clone();
                spawn_web_search_or_open(&txt);
            }
            "ctx:send_to_agent" => {
                if !self.is_external_secure_input() {
                    self.run_external_action("copy", conn);
                }
                if !self.is_panel_open(ModeId::Agent) {
                    self.toggle_panel_in_layout(ModeId::Agent, qh);
                }
            }
            "ctx:toggle_nine_grid" => {
                self.toggle_panel_in_layout(ModeId::NineGrid, qh);
                self.reevaluate_cached_context(qh);
            }
            "ctx:toggle_keyboard" => {
                self.toggle_panel_in_layout(ModeId::Keyboard, qh);
                self.reevaluate_cached_context(qh);
            }
            "ctx:win_left"
            | "ctx:win_right"
            | "ctx:win_top"
            | "ctx:win_bottom"
            | "ctx:win_max_restore"
            | "ctx:win_center"
            | "ctx:win_fullscreen"
            | "ctx:win_minimize"
            | "ctx:win_next_display"
            | "ctx:win_close" => {
                #[cfg(target_os = "macos")]
                {
                    use crate::macos::{
                        GG_WIN_ACT_BOTTOM_HALF, GG_WIN_ACT_CENTER, GG_WIN_ACT_CLOSE,
                        GG_WIN_ACT_FULLSCREEN, GG_WIN_ACT_LEFT_HALF, GG_WIN_ACT_MAXIMIZE_RESTORE,
                        GG_WIN_ACT_MINIMIZE, GG_WIN_ACT_NEXT_DISPLAY, GG_WIN_ACT_RIGHT_HALF,
                        GG_WIN_ACT_TOP_HALF,
                    };
                    let code = match act {
                        "ctx:win_left" => GG_WIN_ACT_LEFT_HALF,
                        "ctx:win_right" => GG_WIN_ACT_RIGHT_HALF,
                        "ctx:win_top" => GG_WIN_ACT_TOP_HALF,
                        "ctx:win_bottom" => GG_WIN_ACT_BOTTOM_HALF,
                        "ctx:win_max_restore" => GG_WIN_ACT_MAXIMIZE_RESTORE,
                        "ctx:win_center" => GG_WIN_ACT_CENTER,
                        "ctx:win_fullscreen" => GG_WIN_ACT_FULLSCREEN,
                        "ctx:win_minimize" => GG_WIN_ACT_MINIMIZE,
                        "ctx:win_next_display" => GG_WIN_ACT_NEXT_DISPLAY,
                        _ => GG_WIN_ACT_CLOSE,
                    };
                    unsafe {
                        crate::macos::gg_macos_window_action(code);
                    }
                    if matches!(act, "ctx:win_close" | "ctx:win_minimize") {
                        self.context_engine.window_mode_latched = false;
                    }
                }
                self.pending_context_refresh_at =
                    Some(Instant::now() + Duration::from_millis(90));
            }
            other => {
                if was_quick_ring {
                    self.sync_context_ui(qh);
                }
                if parse_layout_action(other).is_some() {
                    self.dispatch_radial_action(other, conn, qh);
                    return;
                }
                if matches!(other, "key:CMD+O" | "key:CTRL+CMD+N") {
                    self.disable_finder_multiselect_if_active();
                }
                self.run_external_action(other, conn);
                if matches!(other, "copy" | "cut") {
                    #[cfg(target_os = "macos")]
                    unsafe {
                        crate::macos::gg_macos_clear_touch_select_range();
                    }
                }
                self.pending_context_refresh_at =
                    Some(Instant::now() + Duration::from_millis(85));
            }
        }
    }

    // ====================== 手机式双水滴选区手柄与活动窗口切换浮窗 ======================

    fn clamp_handle_origin(&self, wx: i32, wy: i32) -> (i32, i32) {
        let max_x = (self.screen_w as i32 - SEL_HANDLE_W as i32).max(0);
        let max_y = (self.screen_h as i32 - SEL_HANDLE_H as i32).max(20);
        (wx.clamp(0, max_x), wy.clamp(20, max_y))
    }

    fn sync_selection_handles(&mut self, qh: &QueueHandle<Self>) {
        let snap = &self.context_engine.last_snapshot;
        let allow_handles = !self.ball_hidden
            && self.radial_state.is_none()
            && self.config.smart_context.enabled
            && self.config.smart_context.text_selection_enabled
            && snap.has_selected_text
            && !snap.is_finder;

        let actively_dragging = self
            .selection_handles_state
            .as_ref()
            .and_then(|s| s.dragging_start);

        if let Some(dragging_is_start) = actively_dragging {
            if let (Some(sh), Some(b)) = (&mut self.selection_handles_state, snap.selection_bounds)
            {
                sh.bounds = b;
                if dragging_is_start {
                    let (ex, ey) = selection_handle_window_origin(b.end_x, b.end_y, false);
                    let max_x = (self.screen_w as i32 - SEL_HANDLE_W as i32).max(0);
                    let max_y = (self.screen_h as i32 - SEL_HANDLE_H as i32).max(20);
                    sh.end_win.request_resize_and_move(
                        SEL_HANDLE_W,
                        SEL_HANDLE_H,
                        ex.clamp(0, max_x),
                        ey.clamp(20, max_y),
                    );
                } else {
                    let (sx, sy) = selection_handle_window_origin(b.start_x, b.start_y, true);
                    let max_x = (self.screen_w as i32 - SEL_HANDLE_W as i32).max(0);
                    let max_y = (self.screen_h as i32 - SEL_HANDLE_H as i32).max(20);
                    sh.start_win.request_resize_and_move(
                        SEL_HANDLE_W,
                        SEL_HANDLE_H,
                        sx.clamp(0, max_x),
                        sy.clamp(20, max_y),
                    );
                }
            }
            return;
        }

        if !allow_handles {
            self.selection_handles_state = None;
            return;
        }

        let Some(b) = snap.selection_bounds else {
            self.selection_handles_state = None;
            return;
        };

        let sw_f = self.screen_w as f64;
        let sh_f = self.screen_h as f64;
        let valid_coords = b.start_x >= -60.0
            && b.start_x <= sw_f + 60.0
            && b.start_y >= 0.0
            && b.start_y <= sh_f + 60.0
            && b.end_x >= -60.0
            && b.end_x <= sw_f + 60.0
            && b.end_y >= 0.0
            && b.end_y <= sh_f + 60.0;
        if !valid_coords {
            self.selection_handles_state = None;
            return;
        }

        let (raw_sx, raw_sy) = selection_handle_window_origin(b.start_x, b.start_y, true);
        let (raw_ex, raw_ey) = selection_handle_window_origin(b.end_x, b.end_y, false);
        let (sx, sy) = self.clamp_handle_origin(raw_sx, raw_sy);
        let (ex, ey) = self.clamp_handle_origin(raw_ex, raw_ey);

        if let Some(sh) = &mut self.selection_handles_state {
            sh.bounds = b;
            sh.start_win
                .request_resize_and_move(SEL_HANDLE_W, SEL_HANDLE_H, sx, sy);
            sh.end_win
                .request_resize_and_move(SEL_HANDLE_W, SEL_HANDLE_H, ex, ey);
            return;
        }

        let Some(start_win) = self.create_overlay_window(
            SurfaceRole::SelHandleStart,
            "gesturegear-sel-start",
            qh,
            sx,
            sy,
            SEL_HANDLE_W,
            SEL_HANDLE_H,
        ) else {
            return;
        };
        let Some(end_win) = self.create_overlay_window(
            SurfaceRole::SelHandleEnd,
            "gesturegear-sel-end",
            qh,
            ex,
            ey,
            SEL_HANDLE_W,
            SEL_HANDLE_H,
        ) else {
            return;
        };
        self.selection_handles_state = Some(SelectionHandlesState {
            start_win,
            end_win,
            bounds: b,
            dragging_start: None,
        });
    }

    pub fn trigger_mission_control(&mut self) {
        self.quick_ring_open = false;
        self.quick_ring_anchor = None;
        self.last_ball_tap_at = None;
        self.close_radial_menu();
        self.disarm_touch_select();
        #[cfg(target_os = "macos")]
        unsafe {
            crate::macos::gg_macos_open_mission_control();
        }
        #[cfg(target_os = "linux")]
        {
            let _ = crate::input::hypr_request("dispatch overview:toggle");
        }
    }

    pub fn trigger_app_expose(&mut self) {
        self.quick_ring_open = false;
        self.quick_ring_anchor = None;
        self.last_ball_tap_at = None;
        self.close_radial_menu();
        self.disarm_touch_select();
        #[cfg(target_os = "macos")]
        unsafe {
            crate::macos::gg_macos_open_app_expose();
        }
        #[cfg(target_os = "linux")]
        {
            let _ = crate::input::hypr_request("dispatch overview:toggle");
        }
    }

    pub fn trigger_show_desktop(&mut self) {
        self.quick_ring_open = false;
        self.quick_ring_anchor = None;
        self.last_ball_tap_at = None;
        self.close_radial_menu();
        self.disarm_touch_select();
        #[cfg(target_os = "macos")]
        unsafe {
            crate::macos::gg_macos_show_desktop();
        }
        #[cfg(target_os = "linux")]
        {
            let _ = crate::input::hypr_request("dispatch togglespecialworkspace");
        }
    }

    fn edge_display_scope_code(&self) -> u32 {
        match self
            .config
            .edge_gesture
            .display_scope
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "external" => 1,
            "primary" => 2,
            _ => 0,
        }
    }

    pub fn sync_edge_gesture_runtime(&mut self, qh: &QueueHandle<Self>) {
        #[cfg(target_os = "macos")]
        {
            let ec = self.config.edge_gesture.clone();
            let scope_code = self.edge_display_scope_code();
            unsafe {
                crate::macos::gg_macos_sync_edge_gesture_config(
                    ec.enabled,
                    ec.bottom_enabled,
                    ec.touch_only,
                    ec.fullscreen_double_swipe,
                    scope_code,
                );
            }

            if ec.enabled && ec.bottom_enabled {
                let mut raw_rects = [0.0f64; 48];
                let count = unsafe {
                    crate::macos::gg_macos_list_edge_screens(
                        scope_code,
                        raw_rects.as_mut_ptr(),
                        12,
                    )
                };
                let mut target_screens: Vec<(f64, f64, f64, f64)> = Vec::with_capacity(count.max(1));
                for i in 0..count {
                    target_screens.push((
                        raw_rects[i * 4],
                        raw_rects[i * 4 + 1],
                        raw_rects[i * 4 + 2],
                        raw_rects[i * 4 + 3],
                    ));
                }
                if target_screens.is_empty() {
                    let mut sx = 0.0;
                    let mut sy = 0.0;
                    let mut sw = self.screen_w as f64;
                    let mut sh = self.screen_h as f64;
                    unsafe {
                        crate::macos::gg_macos_get_edge_home_screen_rect(
                            scope_code, &mut sx, &mut sy, &mut sw, &mut sh,
                        );
                    }
                    target_screens.push((sx, sy, sw, sh));
                }

                while self.home_bar_grabs.len() > target_screens.len() {
                    self.home_bar_grabs.pop();
                }

                for (idx, &(sx, sy, sw, sh)) in target_screens.iter().enumerate() {
                    // 离底边留出 4pt 安全间隙，彻底避开自动收缩 Dock 的底边 1px 唤醒线，同时覆盖最大化窗口底边缩放框
                    let gx = (sx + (sw - HOME_BAR_GRAB_W as f64) * 0.5).round() as i32;
                    let gy = (sy + sh - HOME_BAR_GRAB_H as f64 - 4.0).round() as i32;
                    let scr_orig = (sx.round() as i32, sy.round() as i32);
                    if let Some(slot) = self.home_bar_grabs.get_mut(idx) {
                        slot.screen_origin = scr_orig;
                        slot.window.request_resize_and_move(
                            HOME_BAR_GRAB_W,
                            HOME_BAR_GRAB_H,
                            gx,
                            gy,
                        );
                        slot.window.set_full_input_region();
                        slot.window.needs_redraw = true;
                    } else if let Some(win) = self.create_overlay_window(
                        SurfaceRole::HomeBar,
                        "gesturegear-home-bar-grab",
                        qh,
                        gx,
                        gy,
                        HOME_BAR_GRAB_W,
                        HOME_BAR_GRAB_H,
                    ) {
                        win.set_full_input_region();
                        self.home_bar_grabs.push(HomeBarGrabSlot {
                            window: win,
                            screen_origin: scr_orig,
                            hidden_during_drag: false,
                        });
                    }
                }

                let (sx0, sy0, sw0, sh0) = target_screens[0];
                let hx = (sx0 + (sw0 - HOME_BAR_WIN_W as f64) * 0.5).round() as i32;
                let hy = (sy0 + sh0 - HOME_BAR_WIN_H as f64).round() as i32;
                let is_dim = self.is_idle_dimmed;
                if let Some(hb) = &mut self.home_bar_state {
                    hb.visual.show_idle_pill = false;
                    hb.visual.dimmed = is_dim;
                    if !hb.visual.active && !hb.visual.hold_triggered && !hb.visual.wake_hint {
                        hb.window.request_resize_and_move(HOME_BAR_WIN_W, HOME_BAR_WIN_H, hx, hy);
                    }
                    unsafe {
                        crate::macos::gg_macos_window_set_ignores_mouse(hb.window.handle, true);
                    }
                    hb.window.needs_redraw = true;
                } else if let Some(win) = self.create_overlay_window_with_input(
                    SurfaceRole::HomeBarHud,
                    "gesturegear-home-bar-hud",
                    qh,
                    hx,
                    hy,
                    HOME_BAR_WIN_W,
                    HOME_BAR_WIN_H,
                    true,
                ) {
                    self.home_bar_state = Some(HomeBarState {
                        window: win,
                        visual: HomeBarVisualState {
                            show_idle_pill: false,
                            dimmed: is_dim,
                            ..HomeBarVisualState::default()
                        },
                        flash_until: None,
                    });
                }
            } else {
                self.home_bar_grabs.clear();
                self.home_bar_state = None;
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = qh;
        }
    }

    #[allow(dead_code)]
    fn execute_edge_gesture_action(
        &mut self,
        act_spec: &str,
        anchor_pt: (f64, f64),
        horiz_dx: f64,
        conn: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        let spec = act_spec.trim();
        let lower = spec.to_ascii_lowercase();
        match lower.as_str() {
            "" | "none" | "off" => {}
            "mission_control" => self.trigger_mission_control(),
            "app_expose" => self.trigger_app_expose(),
            "show_desktop" => self.trigger_show_desktop(),
            "launchpad" => {
                self.run_external_action("launchpad", conn);
            }
            "quick_ring" => {
                self.close_radial_menu();
                self.disarm_touch_select();
                self.quick_ring_open = true;
                self.quick_ring_anchor = Some((
                    anchor_pt.0,
                    (anchor_pt.1 - 36.0).max(64.0),
                ));
                self.sync_context_ui(qh);
            }
            "toggle_panels" => {
                if self.ball_hidden {
                    self.set_ball_hidden(false, Some(conn), qh);
                }
                self.quick_ring_open = false;
                self.quick_ring_anchor = None;
                self.close_radial_menu();
                self.toggle_last_panel_layout(qh);
                self.reevaluate_cached_context(qh);
            }
            "switch_space" => {
                let dir_act = if horiz_dx >= 0.0 {
                    "switch_space_left"
                } else {
                    "switch_space_right"
                };
                self.run_external_action(dir_act, conn);
            }
            "switch_app" => {
                self.input_engine.send_key_chord(conn, MOD_SUPER, KEY_TAB);
            }
            _ => {
                self.run_external_action(spec, conn);
            }
        }
    }
}

// ====================== macOS 事件派发实现 ======================

#[cfg(target_os = "macos")]
impl AppState {
    fn mac_trackpad_y(&self, w: &LayerWindow) -> i32 {
        self.mac_keyboard.avoid_y(
            (
                w.pos.target_x,
                w.pos.target_y,
                w.logical_w as i32,
                w.logical_h as i32,
            ),
            0,
            self.screen_h as i32,
        )
    }

    fn mac_ball_position(&self, x: i32, y: i32) -> (i32, i32) {
        if self.mac_keyboard.height == 0 {
            return (x, y);
        }
        let size = self.ball_surface_size() as i32;
        // Account for the layout picker and the largest context ring, including
        // the same shadow padding as RadialLayout::compute.
        let radius = self.config.radial.outer_radius
            .max(154.0)
            .max(156.0 * self.config.smart_context.scale.clamp(0.75, 1.5));
        let extra = (radius.ceil() as i32 + 22 - size / 2).max(0);
        let top = self.mac_keyboard.avoid_y((x, y, size, size), extra, self.screen_h as i32);
        if let Some(tp) = &self.trackpad_state {
            let w = &tp.window;
            let px = w.pos.target_x;
            let py = self.mac_trackpad_y(w);
            if (top != y || py != w.pos.target_y)
                && top + size > py
                && top < py + w.logical_h as i32
                && x + size > px
                && x < px + w.logical_w as i32
            {
                let candidates = [px - size - 6, px + w.logical_w as i32 + 6];
                if let Some(left) = candidates.into_iter()
                    .filter(|&v| v >= 4 && v + size + 4 <= self.screen_w as i32)
                    .min_by_key(|&v| (v - x).abs())
                {
                    return (left, top);
                }
            }
        }
        (x, top)
    }

    fn commit_mac_panel_positions(&mut self, qh: &QueueHandle<Self>) {
        if !self.has_active_pointer_gesture() {
            self.mac_keyboard = self.mac_pending_keyboard;
        }
        let pad_y = self.trackpad_state.as_ref().map(|tp| self.mac_trackpad_y(&tp.window));
        if let (Some(tp), Some(y)) = (&mut self.trackpad_state, pad_y) {
            tp.window.commit_display_position(tp.window.pos.target_x, y);
        }
        let Some(bw) = &self.ball_win else { return };
        let (x, y) = (bw.pos.target_x, bw.pos.target_y);
        let (left, top) = self.mac_ball_position(x, y);
        if (left, top) == (bw.pos.active_x, bw.pos.active_y) && !bw.force_position_sync {
            return;
        }
        if let Some(bw) = &mut self.ball_win {
            bw.commit_display_position(left, top);
        }
        if self.context_bar_state.is_some() && self.quick_ring_anchor.is_none() {
            self.reposition_context_bar_for_ball(x, y, qh);
        }
        let half = self.ball_surface_size() as f32 * 0.5;
        if let Some(rs) = &mut self.radial_state {
            let layout = RadialLayout::compute(
                left as f32 + half,
                top as f32 + half,
                self.screen_w,
                self.screen_h,
                rs.layout.inner_r,
                rs.layout.outer_r,
                rs.items.len(),
            );
            rs.window.request_resize_and_move(
                layout.surf_w, layout.surf_h, layout.surf_x, layout.surf_y,
            );
            rs.layout = layout;
            rs.active_sector = None;
            rs.window.needs_redraw = true;
        }
    }

    fn mac_window_origin(&self, role: SurfaceRole, win_id: u64) -> Option<(i32, i32)> {
        let win = match role {
            SurfaceRole::Ball => self.ball_win.as_ref()?,
            SurfaceRole::Radial => &self.radial_state.as_ref()?.window,
            SurfaceRole::Trackpad => &self.trackpad_state.as_ref()?.window,
            SurfaceRole::Keyboard => &self.keyboard_state.as_ref()?.window,
            SurfaceRole::NineGrid => &self.nine_grid_state.as_ref()?.window,
            SurfaceRole::Agent => &self.agent_state.as_ref()?.window,
            SurfaceRole::Settings => &self.settings_state.as_ref()?.window,
            SurfaceRole::ContextBar => &self.context_bar_state.as_ref()?.window,
            SurfaceRole::SelHandleStart => &self.selection_handles_state.as_ref()?.start_win,
            SurfaceRole::SelHandleEnd => &self.selection_handles_state.as_ref()?.end_win,
            SurfaceRole::HomeBar => {
                let slot = self
                    .home_bar_grabs
                    .iter()
                    .find(|s| s.window.win_id == win_id)?;
                return Some((slot.window.pos.active_x, slot.window.pos.active_y));
            }
            SurfaceRole::HomeBarHud => &self.home_bar_state.as_ref()?.window,
            SurfaceRole::CursorBeacon => &self.cursor_beacon_state.as_ref()?.window,
        };
        if win.win_id == win_id {
            Some((win.pos.active_x, win.pos.active_y))
        } else {
            None
        }
    }

    fn mac_live_window_exists(&self, win_id: u64) -> bool {
        [
            self.ball_win.as_ref().map(|w| w.win_id),
            self.radial_state.as_ref().map(|s| s.window.win_id),
            self.trackpad_state.as_ref().map(|s| s.window.win_id),
            self.keyboard_state.as_ref().map(|s| s.window.win_id),
            self.nine_grid_state.as_ref().map(|s| s.window.win_id),
            self.agent_state.as_ref().map(|s| s.window.win_id),
            self.settings_state.as_ref().map(|s| s.window.win_id),
            self.context_bar_state.as_ref().map(|s| s.window.win_id),
            self.selection_handles_state
                .as_ref()
                .map(|s| s.start_win.win_id),
            self.selection_handles_state
                .as_ref()
                .map(|s| s.end_win.win_id),
            self.cursor_beacon_state.as_ref().map(|s| s.window.win_id),
        ]
        .into_iter()
        .flatten()
        .any(|id| id == win_id)
            || self
                .mac_deferred_destroy_windows
                .iter()
                .any(|w| w.win_id == win_id)
    }

    fn prune_orphaned_mac_direct_touches(&mut self) {
        if self.mac_direct_touches.is_empty() {
            return;
        }
        let stale: Vec<i32> = self
            .mac_direct_touches
            .iter()
            .filter_map(|(&tid, route)| {
                let alive = match route.kind {
                    MacDirectTouchKind::Standard { role, win_id } => {
                        self.mac_window_origin(role, win_id).is_some()
                    }
                    MacDirectTouchKind::SelectionHandle { is_start } => {
                        let target_role = if is_start {
                            SurfaceRole::SelHandleStart
                        } else {
                            SurfaceRole::SelHandleEnd
                        };
                        self.mac_window_origin(target_role, route.source_win_id)
                            .is_some()
                    }
                    MacDirectTouchKind::Ignored => self.mac_live_window_exists(route.source_win_id),
                };
                (!alive).then_some(tid)
            })
            .collect();
        for tid in stale {
            self.mac_direct_touches.remove(&tid);
        }
        if self.mac_direct_touches.is_empty() && self.mac_pointer_grab.is_none() {
            self.mac_deferred_destroy_windows.clear();
        }
    }

    fn has_active_trackpad_direct_touch(&self) -> bool {
        self.mac_direct_touches.values().any(|r| {
            matches!(
                r.kind,
                MacDirectTouchKind::Standard {
                    role: SurfaceRole::Trackpad,
                    ..
                }
            )
        })
    }

    fn cancel_mac_direct_touch_by_id(&mut self, tid: i32, route: MacDirectTouchRoute, conn: &Connection) {
        match route.kind {
            MacDirectTouchKind::Standard {
                role: SurfaceRole::Ball,
                ..
            } => {
                let owns_ball = matches!(
                    self.ball_gesture,
                    BallGesture::Pressed {
                        touch_id: Some(btid),
                        ..
                    }
                    | BallGesture::Dragging {
                        touch_id: Some(btid),
                        ..
                    }
                    | BallGesture::RadialHold {
                        touch_id: Some(btid),
                        ..
                    } if btid == tid
                );
                if owns_ball {
                    self.ball_gesture = BallGesture::Idle;
                    self.ball_press_from_ring_hub = false;
                    self.close_radial_menu();
                    if let Some(bw) = &mut self.ball_win {
                        bw.needs_redraw = true;
                    }
                }
            }
            MacDirectTouchKind::Standard {
                role: SurfaceRole::Trackpad,
                ..
            } => {
                if self.input_engine.drag_locked
                    && self.trackpad_state.as_ref()
                        .and_then(|tp| tp.touches.get(&tid))
                        .is_some_and(TrackpadTouchPoint::is_drag_contact)
                {
                    self.interrupt_drag_lock(&crate::macos::PlatformQh::new());
                    return;
                }
                let mut pad_became_idle = false;
                let voice_owned = self
                    .trackpad_state
                    .as_ref()
                    .is_some_and(|tp| tp.voice_touch_id == Some(tid));
                if voice_owned {
                    self.release_trackpad_voice(Some(conn));
                }
                if let Some(tp) = &mut self.trackpad_state {
                    if let Some(pt) = tp.touches.remove(&tid) {
                        match pt.zone {
                            TrackpadHit::HeaderDrag => tp.header_grab = None,
                            TrackpadHit::ResizeHandle => tp.resize_grab = None,
                            TrackpadHit::BtnLeft => {
                                tp.btn_left_finger_held = tp
                                    .touches
                                    .values()
                                    .any(|p| p.zone == TrackpadHit::BtnLeft);
                                if !tp.btn_left_finger_held
                                    && !tp.double_tap_dragging
                                    && !self.input_engine.drag_locked
                                {
                                    self.input_engine.set_left_button(false);
                                }
                            }
                            TrackpadHit::ScrollStrip => {
                                self.input_engine.scroll_stop();
                            }
                            TrackpadHit::MainPad => {
                                let rem = tp
                                    .touches
                                    .values()
                                    .filter(|p| p.zone == TrackpadHit::MainPad)
                                    .count();
                                if rem == 0 {
                                    pad_became_idle = true;
                                    tp.touch_indicator = None;
                                    tp.two_finger_gesture = false;
                                    tp.two_finger_start = None;
                                    tp.two_finger_last_center = None;
                                    tp.two_finger_moved = 0.0;
                                    if tp.double_tap_dragging {
                                        tp.double_tap_dragging = false;
                                        if !tp.btn_left_finger_held
                                            && !self.input_engine.drag_locked
                                        {
                                            self.input_engine.set_left_button(false);
                                        }
                                    }
                                    self.input_engine.scroll_stop();
                                } else {
                                    tp.two_finger_last_center = None;
                                }
                            }
                            _ => {}
                        }
                    }
                    if tp.touches.is_empty() {
                        if (tp.btn_left_finger_held || tp.double_tap_dragging)
                            && !self.input_engine.drag_locked
                        {
                            self.input_engine.set_left_button(false);
                        }
                        tp.btn_left_finger_held = false;
                        tp.double_tap_dragging = false;
                        tp.last_single_tap = None;
                        tp.two_finger_gesture = false;
                        tp.two_finger_start = None;
                        tp.two_finger_last_center = None;
                        tp.two_finger_moved = 0.0;
                        tp.header_grab = None;
                        tp.resize_grab = None;
                        tp.touch_indicator = None;
                        self.input_engine.scroll_stop();
                    }
                    tp.window.needs_redraw = true;
                }
                if pad_became_idle {
                    let qh = crate::macos::PlatformQh::new();
                    self.on_trackpad_pad_fingers_idle(Instant::now(), &qh);
                }
            }
            MacDirectTouchKind::Standard {
                role: SurfaceRole::Keyboard,
                ..
            } => {
                let aux_input = self
                    .keyboard_state
                    .as_ref()
                    .map(|kb| kb.aux_config_input)
                    .unwrap_or(false);
                let route_to_config_text =
                    aux_input || self.is_agent_config_editing() || self.is_settings_editing();
                let mut sync_mods = None;
                let mut release_key = None;
                let mut all_empty = false;

                if let Some(kb) = &mut self.keyboard_state {
                    if kb.repeat_state.is_some_and(|r| r.touch_id == tid) {
                        kb.repeat_state = None;
                    }
                    if let Some(pt) = kb.touches.remove(&tid) {
                        match pt.hit {
                            KeyboardHit::HeaderDrag => kb.header_grab = None,
                            KeyboardHit::ResizeHandle => kb.resize_grab = None,
                            KeyboardHit::Key(k_idx) => {
                                if let Some(spec) = KEYS_87.get(k_idx).copied() {
                                    match spec.kind {
                                        KeyKind::Modifier(mk) => {
                                            kb.modifiers.on_mod_cancel(mk);
                                            sync_mods = Some(kb.modifiers.held_modifiers());
                                        }
                                        KeyKind::CapsLock => {}
                                        KeyKind::Alpha(_)
                                        | KeyKind::Dual
                                        | KeyKind::Function
                                        | KeyKind::Action => {
                                            if !route_to_config_text {
                                                release_key = kb.last_release(&pt);
                                            }
                                        }
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                    if kb.touches.is_empty() {
                        all_empty = true;
                        kb.header_grab = None;
                        kb.resize_grab = None;
                        kb.repeat_state = None;
                        kb.shortcut_flash = None;
                        kb.modifiers.clear_held_on_cancel();
                        sync_mods = Some(kb.modifiers.held_modifiers());
                    }
                    kb.window.needs_redraw = true;
                }
                if !route_to_config_text {
                    if let Some((mods, keycode)) = release_key {
                        self.input_engine.vk_key_up(mods, keycode);
                    }
                    if let Some(mods) = sync_mods {
                        self.input_engine.sync_vk_modifiers(mods);
                    }
                    if all_empty && !self.input_engine.is_holding_chord() {
                        let locked = self
                            .keyboard_state
                            .as_ref()
                            .map(|kb| kb.modifiers.locked_caps_mask())
                            .unwrap_or(0);
                        if locked == 0 {
                            self.input_engine.release_all_vk_keys();
                        }
                    }
                }
                if let Some(bw) = &mut self.ball_win {
                    bw.needs_redraw = true;
                }
            }
            MacDirectTouchKind::Standard {
                role: SurfaceRole::NineGrid,
                ..
            } => {
                let mut now_empty = false;
                if let Some(ng) = &mut self.nine_grid_state {
                    if let Some(pt) = ng.touches.remove(&tid) {
                        if pt.hit == NineGridHit::HeaderDrag {
                            ng.header_grab = None;
                        } else if pt.hit == NineGridHit::ResizeHandle {
                            ng.resize_grab = None;
                        }
                    }
                    if ng.touches.is_empty() {
                        now_empty = true;
                    } else {
                        ng.gesture.reset();
                        if let Some(rem) = ng.touches.values().max_by_key(|t| t.stroke.down_at) {
                            ng.gesture.pressed_hit = Some(rem.hit);
                            ng.gesture.press_origin = (rem.stroke.start_lx, rem.stroke.start_ly);
                            ng.gesture.last_pos = (rem.stroke.last_lx, rem.stroke.last_ly);
                            ng.gesture.press_at = Some(rem.stroke.down_at);
                        }
                        ng.window.needs_redraw = true;
                    }
                }
                if now_empty {
                    self.on_nine_grid_touch_cancel();
                }
            }
            MacDirectTouchKind::Standard {
                role: SurfaceRole::Agent,
                ..
            } => {
                let voice_owned = self
                    .agent_state
                    .as_ref()
                    .is_some_and(|ag| ag.voice_touch_id == Some(tid));
                if voice_owned {
                    self.release_agent_voice(Some(conn));
                }
                let mut stop_scroll = false;
                if let Some(ag) = &mut self.agent_state {
                    if ag.repeat_state.as_ref().is_some_and(|r| r.touch_id == tid) {
                        ag.repeat_state = None;
                    }
                    if let Some(pt) = ag.touches.remove(&tid) {
                        match pt.hit {
                            AgentHit::HeaderDrag => ag.header_grab = None,
                            AgentHit::ResizeHandle => ag.resize_grab = None,
                            AgentHit::ScrollStrip => {
                                ag.scroll_indicator_y = None;
                                ag.scroll_detent_acc = 0.0;
                                stop_scroll = true;
                            }
                            _ => {}
                        }
                    }
                    if ag.touches.is_empty() {
                        ag.header_grab = None;
                        ag.resize_grab = None;
                        ag.repeat_state = None;
                        ag.card_flash = None;
                        ag.scroll_indicator_y = None;
                        ag.scroll_detent_acc = 0.0;
                    }
                    ag.window.needs_redraw = true;
                }
                if stop_scroll {
                    self.input_engine.scroll_stop();
                }
            }
            MacDirectTouchKind::Standard {
                role: SurfaceRole::Settings,
                ..
            } => {
                let mut now_empty = false;
                if let Some(st) = &mut self.settings_state {
                    if let Some(pt) = st.touches.remove(&tid) {
                        if pt.hit == SettingsHit::HeaderDrag {
                            st.header_grab = None;
                        }
                    }
                    now_empty = st.touches.is_empty();
                    st.window.needs_redraw = true;
                }
                if now_empty {
                    self.on_settings_touch_cancel();
                }
            }
            MacDirectTouchKind::Standard {
                role: SurfaceRole::ContextBar,
                ..
            } => {
                let mut release_voice = false;
                let mut now_empty = false;
                if let Some(cb) = &mut self.context_bar_state {
                    if cb.voice_touch_id == Some(tid) {
                        cb.voice_touch_id = None;
                        release_voice = true;
                    }
                    cb.touches.remove(&tid);
                    now_empty = cb.touches.is_empty();
                    cb.window.needs_redraw = true;
                }
                if release_voice {
                    release_voice_key(&mut self.input_engine, Some(conn));
                }
                if now_empty {
                    self.on_context_bar_touch_cancel(conn);
                }
            }
            MacDirectTouchKind::SelectionHandle { is_start } => {
                let mut final_tip = None;
                if let Some(sh) = &mut self.selection_handles_state {
                    if sh.dragging_start == Some(is_start) {
                        sh.dragging_start = None;
                        let win = if is_start {
                            sh.start_win.needs_redraw = true;
                            &sh.start_win
                        } else {
                            sh.end_win.needs_redraw = true;
                            &sh.end_win
                        };
                        final_tip = Some(selection_handle_tip_from_window(
                            win.pos.target_x as f64,
                            win.pos.target_y as f64,
                            is_start,
                        ));
                    }
                }
                if let Some((tip_x, tip_y)) = final_tip {
                    if !cfg!(test) {
                        unsafe {
                            crate::macos::gg_macos_selection_drag_end(
                                tip_x,
                                (tip_y - 9.0).max(4.0),
                                is_start,
                            );
                        }
                    }
                }
            }
            MacDirectTouchKind::Standard {
                role:
                    SurfaceRole::Radial
                    | SurfaceRole::SelHandleStart
                    | SurfaceRole::SelHandleEnd
                    | SurfaceRole::HomeBar
                    | SurfaceRole::HomeBarHud
                    | SurfaceRole::CursorBeacon,
                ..
            }
            | MacDirectTouchKind::Ignored => {}
        }
    }

    fn handle_macos_direct_touch_event(
        &mut self,
        ev: crate::macos::GgMacRawEvent,
        conn: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        use crate::macos::{
            GG_EV_MOUSE_DOWN, GG_EV_MOUSE_DRAGGED, GG_EV_MOUSE_UP, GG_EV_TOUCH_CANCEL,
        };

        match ev.kind {
            GG_EV_TOUCH_CANCEL => {
                if ev.touch_id > 0 {
                    let matches_source = self
                        .mac_direct_touches
                        .get(&ev.touch_id)
                        .is_some_and(|r| r.source_win_id == ev.win_id);
                    if !matches_source {
                        return;
                    }
                    if let Some(route) = self.mac_direct_touches.remove(&ev.touch_id) {
                        self.cancel_mac_direct_touch_by_id(ev.touch_id, route, conn);
                    }
                } else {
                    let mut matching: Vec<i32> = self
                        .mac_direct_touches
                        .iter()
                        .filter_map(|(&tid, r)| (r.source_win_id == ev.win_id).then_some(tid))
                        .collect();
                    matching.sort_unstable();
                    for tid in matching {
                        if let Some(route) = self.mac_direct_touches.remove(&tid) {
                            self.cancel_mac_direct_touch_by_id(tid, route, conn);
                        }
                    }
                }
                if self.mac_direct_touches.is_empty() && self.mac_pointer_grab.is_none() {
                    self.mac_deferred_destroy_windows.clear();
                }
            }
            GG_EV_MOUSE_DOWN => {
                // 单指针鼠标拖拽进行中时，与直触保持互斥保护
                if self.mac_pointer_grab.is_some() {
                    return;
                }
                let tid = if ev.touch_id > 0 { ev.touch_id } else { 1 };
                if self.mac_direct_touches.contains_key(&tid) {
                    return;
                }
                let Some(role) = SurfaceRole::from_u32(ev.role) else {
                    return;
                };
                let Some((wx, wy)) = self.mac_window_origin(role, ev.win_id) else {
                    return;
                };
                if self.mac_direct_touches.is_empty() {
                    self.mac_deferred_destroy_windows.clear();
                }
                let lx = ev.global_x - wx as f64;
                let ly = ev.global_y - wy as f64;

                match role {
                    SurfaceRole::Ball => {
                        if !matches!(self.ball_gesture, BallGesture::Idle) {
                            self.mac_direct_touches.insert(
                                tid,
                                MacDirectTouchRoute {
                                    source_win_id: ev.win_id,
                                    kind: MacDirectTouchKind::Ignored,
                                    grab_offset_x: 0.0,
                                    grab_offset_y: 0.0,
                                },
                            );
                            return;
                        }
                        self.mac_direct_touches.insert(
                            tid,
                            MacDirectTouchRoute {
                                source_win_id: ev.win_id,
                                kind: MacDirectTouchKind::Standard {
                                    role,
                                    win_id: ev.win_id,
                                },
                                grab_offset_x: 0.0,
                                grab_offset_y: 0.0,
                            },
                        );
                        self.on_ball_press(Some(tid), lx, ly);
                    }
                    SurfaceRole::Radial => {
                        let radial_busy = !matches!(self.ball_gesture, BallGesture::Idle)
                            || self.mac_direct_touches.values().any(|r| {
                                matches!(
                                    r.kind,
                                    MacDirectTouchKind::Standard {
                                        role: SurfaceRole::Radial,
                                        ..
                                    }
                                )
                            });
                        self.mac_direct_touches.insert(
                            tid,
                            MacDirectTouchRoute {
                                source_win_id: ev.win_id,
                                kind: if radial_busy {
                                    MacDirectTouchKind::Ignored
                                } else {
                                    MacDirectTouchKind::Standard {
                                        role,
                                        win_id: ev.win_id,
                                    }
                                },
                                grab_offset_x: 0.0,
                                grab_offset_y: 0.0,
                            },
                        );
                        if !radial_busy {
                            self.on_radial_tap(lx, ly, conn, qh);
                        }
                    }
                    SurfaceRole::Trackpad => {
                        let (hit, first_finger) = self
                            .trackpad_state
                            .as_ref()
                            .map(|tp| (tp.zones.hit_test(lx, ly), tp.touches.is_empty()))
                            .unwrap_or((TrackpadHit::Background, true));
                        if first_finger {
                            // NSTouch follows the finger independently of the cursor. Use
                            // panel-local deltas, never a global drag tap or dissociation.
                            self.input_engine.sync_direct_touch_target();
                        }
                        if hit == TrackpadHit::ScrollStrip {
                            self.input_engine.warp_to_target();
                        }
                        self.mac_direct_touches.insert(
                            tid,
                            MacDirectTouchRoute {
                                source_win_id: ev.win_id,
                                kind: MacDirectTouchKind::Standard {
                                    role,
                                    win_id: ev.win_id,
                                },
                                grab_offset_x: 0.0,
                                grab_offset_y: 0.0,
                            },
                        );
                        self.on_trackpad_touch_down(tid, lx, ly, conn, qh);
                    }
                    SurfaceRole::Keyboard => {
                        self.mac_direct_touches.insert(
                            tid,
                            MacDirectTouchRoute {
                                source_win_id: ev.win_id,
                                kind: MacDirectTouchKind::Standard {
                                    role,
                                    win_id: ev.win_id,
                                },
                                grab_offset_x: 0.0,
                                grab_offset_y: 0.0,
                            },
                        );
                        self.on_keyboard_touch_down(tid, lx, ly, conn, qh);
                    }
                    SurfaceRole::NineGrid => {
                        self.mac_direct_touches.insert(
                            tid,
                            MacDirectTouchRoute {
                                source_win_id: ev.win_id,
                                kind: MacDirectTouchKind::Standard {
                                    role,
                                    win_id: ev.win_id,
                                },
                                grab_offset_x: 0.0,
                                grab_offset_y: 0.0,
                            },
                        );
                        self.on_nine_grid_touch_down(tid, lx, ly, conn, qh);
                    }
                    SurfaceRole::Agent => {
                        let is_wheel_strip = self
                            .agent_state
                            .as_ref()
                            .map(|ag| {
                                ag.config_ui.is_none()
                                    && ag.layout.hit_test(lx, ly) == AgentHit::ScrollStrip
                                    && ag.layout.scroll_mode == ScrollStripMode::Wheel
                            })
                            .unwrap_or(false);
                        if is_wheel_strip {
                            self.input_engine.sync_direct_touch_target();
                            self.input_engine.warp_to_target();
                        }
                        self.mac_direct_touches.insert(
                            tid,
                            MacDirectTouchRoute {
                                source_win_id: ev.win_id,
                                kind: MacDirectTouchKind::Standard {
                                    role,
                                    win_id: ev.win_id,
                                },
                                grab_offset_x: 0.0,
                                grab_offset_y: 0.0,
                            },
                        );
                        self.on_agent_touch_down(tid, lx, ly, conn, qh);
                    }
                    SurfaceRole::Settings => {
                        self.mac_direct_touches.insert(
                            tid,
                            MacDirectTouchRoute {
                                source_win_id: ev.win_id,
                                kind: MacDirectTouchKind::Standard {
                                    role,
                                    win_id: ev.win_id,
                                },
                                grab_offset_x: 0.0,
                                grab_offset_y: 0.0,
                            },
                        );
                        self.on_settings_touch_down(tid, lx, ly);
                    }
                    SurfaceRole::ContextBar => {
                        let (hit, is_ring) = self
                            .context_bar_state
                            .as_ref()
                            .map(|cb| (Some(cb.layout.hit_test(lx, ly)), cb.layout.is_ring()))
                            .unwrap_or((None, false));
                        let in_ball_mode = (self.quick_ring_open
                            && self.quick_ring_anchor.is_none()
                            && !self.ball_hidden)
                            || (!self.quick_ring_open
                                && !self
                                    .config
                                    .smart_context
                                    .position_mode
                                    .eq_ignore_ascii_case("cursor"));
                        if is_ring && hit == Some(RadialHit::Center) && in_ball_mode {
                            if !matches!(self.ball_gesture, BallGesture::Idle) {
                                self.mac_direct_touches.insert(
                                    tid,
                                    MacDirectTouchRoute {
                                        source_win_id: ev.win_id,
                                        kind: MacDirectTouchKind::Ignored,
                                        grab_offset_x: 0.0,
                                        grab_offset_y: 0.0,
                                    },
                                );
                                return;
                            }
                            if let Some((bwid, bx, by)) = self
                                .ball_win
                                .as_ref()
                                .map(|bw| (bw.win_id, bw.pos.active_x, bw.pos.active_y))
                            {
                                let blx = ev.global_x - bx as f64;
                                let bly = ev.global_y - by as f64;
                                self.mac_direct_touches.insert(
                                    tid,
                                    MacDirectTouchRoute {
                                        source_win_id: ev.win_id,
                                        kind: MacDirectTouchKind::Standard {
                                            role: SurfaceRole::Ball,
                                            win_id: bwid,
                                        },
                                        grab_offset_x: 0.0,
                                        grab_offset_y: 0.0,
                                    },
                                );
                                self.on_ball_press_ext(Some(tid), blx, bly, true);
                            }
                        } else {
                            self.mac_direct_touches.insert(
                                tid,
                                MacDirectTouchRoute {
                                    source_win_id: ev.win_id,
                                    kind: MacDirectTouchKind::Standard {
                                        role,
                                        win_id: ev.win_id,
                                    },
                                    grab_offset_x: 0.0,
                                    grab_offset_y: 0.0,
                                },
                            );
                            self.on_context_bar_touch_down(tid, lx, ly, conn, qh);
                        }
                    }
                    SurfaceRole::SelHandleStart | SurfaceRole::SelHandleEnd => {
                        let already_dragging = self
                            .selection_handles_state
                            .as_ref()
                            .is_some_and(|sh| sh.dragging_start.is_some())
                            || self.mac_direct_touches.values().any(|r| {
                                matches!(r.kind, MacDirectTouchKind::SelectionHandle { .. })
                            });
                        if already_dragging {
                            self.mac_direct_touches.insert(
                                tid,
                                MacDirectTouchRoute {
                                    source_win_id: ev.win_id,
                                    kind: MacDirectTouchKind::Ignored,
                                    grab_offset_x: 0.0,
                                    grab_offset_y: 0.0,
                                },
                            );
                            return;
                        }
                        let is_start = role == SurfaceRole::SelHandleStart;
                        self.touch_activity();
                        if let Some(sh) = &mut self.selection_handles_state {
                            sh.dragging_start = Some(is_start);
                            if is_start {
                                sh.start_win.needs_redraw = true;
                            } else {
                                sh.end_win.needs_redraw = true;
                            }
                            let b = sh.bounds;
                            let (anchor_x, anchor_y, target_x, target_y) = if is_start {
                                (
                                    (b.end_x - 2.0).max(2.0),
                                    b.end_mid_y,
                                    b.start_x,
                                    b.start_mid_y,
                                )
                            } else {
                                (
                                    b.start_x + 2.0,
                                    b.start_mid_y,
                                    b.end_x,
                                    b.end_mid_y,
                                )
                            };
                            if !cfg!(test) {
                                unsafe {
                                    crate::macos::gg_macos_selection_drag_begin(
                                        anchor_x,
                                        anchor_y,
                                        target_x,
                                        target_y,
                                        is_start,
                                    );
                                }
                            }
                            self.mac_direct_touches.insert(
                                tid,
                                MacDirectTouchRoute {
                                    source_win_id: ev.win_id,
                                    kind: MacDirectTouchKind::SelectionHandle { is_start },
                                    grab_offset_x: lx,
                                    grab_offset_y: ly,
                                },
                            );
                        }
                    }
                    SurfaceRole::HomeBar | SurfaceRole::HomeBarHud | SurfaceRole::CursorBeacon => {}
                }
            }
            GG_EV_MOUSE_DRAGGED => {
                let tid = if ev.touch_id > 0 { ev.touch_id } else { 1 };
                let Some(route) = self.mac_direct_touches.get(&tid).copied() else {
                    return;
                };
                if route.source_win_id != ev.win_id {
                    return;
                }
                if matches!(
                    route.kind,
                    MacDirectTouchKind::Standard {
                        role: SurfaceRole::Ball,
                        ..
                    }
                ) && matches!(
                    self.ball_gesture,
                    BallGesture::Pressed {
                        touch_id: Some(btid),
                        ..
                    } if btid == tid
                ) {
                    self.advance_ball_long_press(Instant::now(), qh);
                }

                match route.kind {
                    MacDirectTouchKind::Standard { role, win_id } => {
                        let Some((wx, wy)) = self.mac_window_origin(role, win_id) else {
                            return;
                        };
                        let lx = ev.global_x - wx as f64;
                        let ly = ev.global_y - wy as f64;
                        match role {
                            SurfaceRole::Ball => self.on_ball_motion(Some(tid), lx, ly, conn, qh),
                            SurfaceRole::Trackpad => {
                                self.on_trackpad_touch_motion(tid, lx, ly, conn, qh)
                            }
                            SurfaceRole::Keyboard => {
                                self.on_keyboard_touch_motion(tid, lx, ly, conn, qh)
                            }
                            SurfaceRole::NineGrid => {
                                self.on_nine_grid_touch_motion(tid, lx, ly, conn, qh)
                            }
                            SurfaceRole::Agent => {
                                self.on_agent_touch_motion(tid, lx, ly, conn, qh)
                            }
                            SurfaceRole::Settings => {
                                self.on_settings_touch_motion(tid, lx, ly, conn, qh)
                            }
                            SurfaceRole::ContextBar => {
                                self.on_context_bar_touch_motion(tid, lx, ly)
                            }
                            SurfaceRole::Radial
                            | SurfaceRole::SelHandleStart
                            | SurfaceRole::SelHandleEnd
                            | SurfaceRole::HomeBar
                            | SurfaceRole::HomeBarHud
                            | SurfaceRole::CursorBeacon => {}
                        }
                    }
                    MacDirectTouchKind::SelectionHandle { is_start } => {
                        let raw_wx = (ev.global_x - route.grab_offset_x).round() as i32;
                        let raw_wy = (ev.global_y - route.grab_offset_y).round() as i32;
                        let (cx, cy) = self.clamp_handle_origin(raw_wx, raw_wy);
                        if let Some(sh) = &mut self.selection_handles_state {
                            if is_start {
                                sh.start_win.request_move(cx, cy, conn, qh);
                            } else {
                                sh.end_win.request_move(cx, cy, conn, qh);
                            }
                        }
                        let (tip_x, tip_y) =
                            selection_handle_tip_from_window(cx as f64, cy as f64, is_start);
                        let text_y = (tip_y - 9.0).max(4.0);
                        if !cfg!(test) {
                            unsafe {
                                crate::macos::gg_macos_selection_drag_move(
                                    tip_x, text_y, is_start,
                                );
                            }
                        }
                    }
                    MacDirectTouchKind::Ignored => {}
                }
            }
            GG_EV_MOUSE_UP => {
                let tid = if ev.touch_id > 0 { ev.touch_id } else { 1 };
                let matches_source = self
                    .mac_direct_touches
                    .get(&tid)
                    .is_some_and(|r| r.source_win_id == ev.win_id);
                if !matches_source {
                    return;
                }
                let Some(route) = self.mac_direct_touches.remove(&tid) else {
                    return;
                };
                if matches!(
                    route.kind,
                    MacDirectTouchKind::Standard {
                        role: SurfaceRole::Ball,
                        ..
                    }
                ) && matches!(
                    self.ball_gesture,
                    BallGesture::Pressed {
                        touch_id: Some(btid),
                        ..
                    } if btid == tid
                ) {
                    self.advance_ball_long_press(Instant::now(), qh);
                }

                match route.kind {
                    MacDirectTouchKind::Standard { role, .. } => match role {
                        SurfaceRole::Ball => {
                            if matches!(
                                self.ball_gesture,
                                BallGesture::RadialHold {
                                    touch_id: Some(btid),
                                    ..
                                } if btid == tid
                            ) {
                                if let Some(bw) = &self.ball_win {
                                    let lx = ev.global_x - bw.pos.active_x as f64;
                                    let ly = ev.global_y - bw.pos.active_y as f64;
                                    self.on_ball_motion(Some(tid), lx, ly, conn, qh);
                                }
                            }
                            self.on_ball_release(Some(tid), conn, qh);
                        }
                        SurfaceRole::Trackpad => {
                            let coalesced = self.trackpad_state.as_ref().and_then(|tp| {
                                let p = tp.touches.get(&tid)?;
                                if !(p.zone.is_shortcut()
                                    || matches!(
                                        p.zone,
                                        TrackpadHit::MainPad | TrackpadHit::ScrollStrip
                                    ))
                                {
                                    return None;
                                }
                                let lx = ev.global_x - tp.window.pos.active_x as f64;
                                let ly = ev.global_y - tp.window.pos.active_y as f64;
                                if (lx - p.last_lx).abs() > 1e-6 || (ly - p.last_ly).abs() > 1e-6 {
                                    Some((lx, ly))
                                } else {
                                    None
                                }
                            });
                            if let Some((lx, ly)) = coalesced {
                                self.on_trackpad_touch_motion(tid, lx, ly, conn, qh);
                            }
                            self.on_trackpad_touch_up(tid, conn, qh);
                        }
                        SurfaceRole::Keyboard => self.on_keyboard_touch_up(tid, qh),
                        SurfaceRole::NineGrid => self.on_nine_grid_touch_up(tid, conn, qh),
                        SurfaceRole::Agent => self.on_agent_touch_up(tid, conn, qh),
                        SurfaceRole::Settings => {
                            self.on_settings_touch_up(tid, Some(ev.global_x), conn, qh)
                        }
                        SurfaceRole::ContextBar => self.on_context_bar_touch_up(tid, conn, qh),
                        SurfaceRole::Radial
                        | SurfaceRole::SelHandleStart
                        | SurfaceRole::SelHandleEnd
                        | SurfaceRole::HomeBar
                        | SurfaceRole::HomeBarHud
                        | SurfaceRole::CursorBeacon => {}
                    },
                    MacDirectTouchKind::SelectionHandle { is_start } => {
                        let mut final_tip = None;
                        if let Some(sh) = &mut self.selection_handles_state {
                            sh.dragging_start = None;
                            let win = if is_start {
                                sh.start_win.needs_redraw = true;
                                &sh.start_win
                            } else {
                                sh.end_win.needs_redraw = true;
                                &sh.end_win
                            };
                            final_tip = Some(selection_handle_tip_from_window(
                                win.pos.target_x as f64,
                                win.pos.target_y as f64,
                                is_start,
                            ));
                        }
                        if let Some((tip_x, tip_y)) = final_tip {
                            if !cfg!(test) {
                                unsafe {
                                    crate::macos::gg_macos_selection_drag_end(
                                        tip_x,
                                        (tip_y - 9.0).max(4.0),
                                        is_start,
                                    );
                                }
                            }
                        }
                        self.refresh_platform_context(qh);
                        self.pending_context_refresh_at =
                            Some(Instant::now() + Duration::from_millis(85));
                    }
                    MacDirectTouchKind::Ignored => {}
                }

                if self.mac_direct_touches.is_empty() && self.mac_pointer_grab.is_none() {
                    self.mac_deferred_destroy_windows.clear();
                }
            }
            _ => {}
        }
    }

    pub fn handle_macos_event(
        &mut self,
        ev: crate::macos::GgMacRawEvent,
        conn: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        use crate::macos::{
            GG_DIRECT_TOUCH, GG_EDGE_ROLE_BOTTOM_HORIZ, GG_EDGE_ROLE_BOTTOM_UP,
            GG_EDGE_ROLE_FS_WAKE_HINT, GG_EV_CONTEXT_CHANGED, GG_EV_EDGE_GESTURE_BEGIN,
            GG_EV_EDGE_GESTURE_CANCEL, GG_EV_EDGE_GESTURE_END, GG_EV_EDGE_GESTURE_HOLD,
            GG_EV_EDGE_GESTURE_UPDATE, GG_EV_EXTERNAL_MOUSE_DOWN, GG_EV_FUNCTION_KEYS_CHANGED,
            GG_EV_KEYBOARD_BOUNDS, GG_EV_KEY_CAPTURED, GG_EV_MOUSE_DOWN, GG_EV_MOUSE_DRAGGED,
            GG_EV_MOUSE_MOVED, GG_EV_MOUSE_UP, GG_EV_RIGHT_MOUSE_DOWN, GG_EV_SCREEN_CHANGED,
            GG_EV_SCROLL_WHEEL, GG_EV_TOUCH_CANCEL, GG_EV_TOUCH_SELECT_FINISHED, GG_EV_TRAY_CHECK_UPDATE,
            GG_EV_TRAY_MISSION_CONTROL, GG_EV_TRAY_OPEN_AGENT_CONFIG,
            GG_EV_TRAY_OPEN_CONTEXT_CONFIG, GG_EV_TRAY_OPEN_EDGE_SETTINGS,
            GG_EV_TRAY_OPEN_SETTINGS, GG_EV_TRAY_RESET_POS, GG_EV_TRAY_TOGGLE_AUTOSTART,
            GG_EV_TRAY_TOGGLE_HIDE_BALL, GG_EV_TRAY_TOGGLE_PANEL,
        };

        let direct = ev.flags & GG_DIRECT_TOUCH != 0;
        if direct {
            if matches!(
                ev.kind,
                GG_EV_MOUSE_DOWN | GG_EV_MOUSE_DRAGGED | GG_EV_MOUSE_UP | GG_EV_TOUCH_CANCEL
            ) {
                self.handle_macos_direct_touch_event(ev, conn, qh);
            }
            return;
        }
        if matches!(ev.kind, GG_EV_TOUCH_CANCEL) {
            return;
        }
        // 直触活动期间屏蔽合成或并发的非直触鼠标事件，防止双触发或误释放
        if !self.mac_direct_touches.is_empty()
            && matches!(
                ev.kind,
                GG_EV_MOUSE_DOWN
                    | GG_EV_MOUSE_DRAGGED
                    | GG_EV_MOUSE_UP
                    | GG_EV_RIGHT_MOUSE_DOWN
                    | GG_EV_SCROLL_WHEEL
            )
        {
            return;
        }
        // A busy AppKit queue can deliver the first outward motion after the
        // deadline but before the next render tick. Resolve the hold first.
        if matches!(ev.kind, GG_EV_MOUSE_DRAGGED | GG_EV_MOUSE_UP)
            && matches!(self.ball_gesture, BallGesture::Pressed { touch_id: None, .. })
        {
            self.advance_ball_long_press(Instant::now(), qh);
        }
        match ev.kind {
            crate::macos::GG_EV_CANCEL_DRAG_LOCK => self.interrupt_drag_lock(qh),
            GG_EV_FUNCTION_KEYS_CHANGED => {
                if let Some(kb) = &mut self.keyboard_state {
                    kb.modifiers.standard_function_keys = ev.flags & 1 != 0;
                    kb.window.needs_redraw = true;
                }
            }
            GG_EV_KEYBOARD_BOUNDS => {
                self.mac_pending_keyboard = MacKeyboardBounds {
                    x: ev.global_x as i32,
                    y: ev.global_y as i32,
                    width: ev.width as i32,
                    height: ev.height as i32,
                };
            }
            GG_EV_TRAY_TOGGLE_PANEL => {
                self.handle_tray_event(crate::linux_tray::TrayEvent::TogglePanel, conn, qh);
            }
            GG_EV_TRAY_TOGGLE_HIDE_BALL => {
                self.handle_tray_event(crate::linux_tray::TrayEvent::ToggleHideBall, conn, qh);
            }
            GG_EV_TRAY_TOGGLE_AUTOSTART => {
                self.handle_tray_event(crate::linux_tray::TrayEvent::ToggleAutostart, conn, qh);
            }
            GG_EV_TRAY_MISSION_CONTROL => {
                self.trigger_mission_control();
            }
            GG_EV_KEY_CAPTURED => {
                let cg_keycode = ev.width as u16;
                let mod_bits = ev.flags;
                // 裸按 Esc 取消录制而不覆盖原语音键
                if cg_keycode == 0x35 && mod_bits == 0 {
                    self.set_voice_key_capture(false);
                } else if let Some(spec) =
                    crate::action::macos_cg_to_voice_key_spec(cg_keycode, mod_bits)
                {
                    self.apply_captured_voice_key(spec);
                } else {
                    self.set_voice_key_capture(false);
                }
            }
            GG_EV_TOUCH_SELECT_FINISHED => {
                self.context_engine.last_snapshot.touch_select_armed = false;
                self.refresh_platform_context(qh);
                self.pending_context_refresh_at =
                    Some(Instant::now() + Duration::from_millis(90));
            }
            GG_EV_TRAY_OPEN_SETTINGS => {
                self.handle_tray_event(crate::linux_tray::TrayEvent::OpenSettings, conn, qh);
            }
            GG_EV_TRAY_OPEN_EDGE_SETTINGS => {
                self.close_radial_menu();
                self.open_settings_at_nav(qh, SettingsNavTarget::EdgeGestures, true);
            }
            GG_EV_TRAY_OPEN_CONTEXT_CONFIG => {
                self.close_radial_menu();
                self.open_settings_center(qh, true);
            }
            GG_EV_TRAY_CHECK_UPDATE => {
                self.handle_tray_event(crate::linux_tray::TrayEvent::CheckUpdate, conn, qh);
            }
            GG_EV_TRAY_OPEN_AGENT_CONFIG => {
                self.close_radial_menu();
                self.close_settings_window();
                self.ensure_agent_open_for_config(qh);
                self.open_agent_config_ui(qh);
            }
            GG_EV_TRAY_RESET_POS => {
                self.handle_tray_event(crate::linux_tray::TrayEvent::ResetPos, conn, qh);
            }
            GG_EV_EXTERNAL_MOUSE_DOWN => {
                self.note_cursor_locator_disrupted();
                if !self.input_engine.drag_locked
                    && self.mac_pointer_grab.is_none()
                    && !self.has_active_trackpad_direct_touch()
                {
                    self.input_engine.set_external_target(ev.global_x, ev.global_y);
                    if self.trackpad_state.is_some() {
                        self.sync_cursor_beacon_overlay(Instant::now(), false, false, qh);
                    }
                }
                if self.radial_state.as_ref().map(|r| r.sticky).unwrap_or(false) {
                    self.close_radial_menu();
                }
                if self.quick_ring_open {
                    self.quick_ring_open = false;
                    self.quick_ring_anchor = None;
                    self.last_ball_tap_at = None;
                    self.sync_context_ui(qh);
                }
            }
            GG_EV_EDGE_GESTURE_BEGIN | GG_EV_EDGE_GESTURE_UPDATE => {
                self.touch_activity();
                let sx = ev.local_x;
                let sy = ev.local_y;
                let sw = (ev.width as f64).max(320.0);
                let sh = (ev.height as f64).max(240.0);
                let scr_orig = (sx.round() as i32, sy.round() as i32);

                if matches!(
                    ev.role,
                    GG_EDGE_ROLE_FS_WAKE_HINT | GG_EDGE_ROLE_BOTTOM_UP | GG_EDGE_ROLE_BOTTOM_HORIZ
                ) {
                    for slot in &mut self.home_bar_grabs {
                        let hide = slot.screen_origin == scr_orig;
                        if slot.hidden_during_drag != hide {
                            slot.hidden_during_drag = hide;
                            slot.window.needs_redraw = true;
                        }
                    }
                }

                match ev.role {
                    GG_EDGE_ROLE_FS_WAKE_HINT => {
                        let hx = (sx + (sw - HOME_BAR_WIN_W as f64) * 0.5).round() as i32;
                        let hy = (sy + sh - HOME_BAR_WIN_H as f64).round() as i32;
                        if let Some(hb) = &mut self.home_bar_state {
                            hb.window.request_resize_and_move(
                                HOME_BAR_WIN_W,
                                HOME_BAR_WIN_H,
                                hx,
                                hy,
                            );
                            hb.visual.active = false;
                            hb.visual.wake_hint = true;
                            hb.visual.hold_triggered = false;
                            hb.visual.badge_text = "↑ 全屏防误触 · 再上拉一次触发".into();
                            hb.flash_until = Some(Instant::now() + Duration::from_millis(2150));
                            hb.window.needs_redraw = true;
                        }
                    }
                    GG_EDGE_ROLE_BOTTOM_UP => {
                        let hx = (sx + (sw - HOME_BAR_WIN_W as f64) * 0.5).round() as i32;
                        let hy = (sy + sh - HOME_BAR_WIN_H as f64).round() as i32;
                        let ready = ev.delta_y <= -26.0;
                        let up_act = self
                            .config
                            .edge_gesture
                            .swipe_up_action
                            .trim()
                            .to_ascii_lowercase();
                        let ready_lbl = match up_act.as_str() {
                            "app_expose" => "❐ 松手 · 应用多窗",
                            "show_desktop" => "⊡ 松手 · 显示桌面",
                            _ => "🗂 松手 · 调度中心",
                        };
                        if let Some(hb) = &mut self.home_bar_state {
                            hb.window.request_resize_and_move(
                                HOME_BAR_WIN_W,
                                HOME_BAR_WIN_H,
                                hx,
                                hy,
                            );
                            if !hb.visual.hold_triggered {
                                hb.visual.active = true;
                                hb.visual.wake_hint = false;
                                hb.visual.active_dx = (ev.delta_x as f32) * 0.20;
                                hb.visual.active_dy = ev.delta_y as f32;
                                hb.visual.ready = ready;
                                hb.visual.badge_text = if ready {
                                    ready_lbl.into()
                                } else {
                                    "↑ 继续上拉进多任务".into()
                                };
                                hb.window.needs_redraw = true;
                            }
                        }
                    }
                    GG_EDGE_ROLE_BOTTOM_HORIZ => {
                        let hz_act = self
                            .config
                            .edge_gesture
                            .bottom_horiz_action
                            .trim()
                            .to_ascii_lowercase();
                        if hz_act != "none" && hz_act != "off" {
                            let hx = (sx + (sw - HOME_BAR_WIN_W as f64) * 0.5).round() as i32;
                            let hy = (sy + sh - HOME_BAR_WIN_H as f64).round() as i32;
                            let ready = ev.delta_x.abs() >= 38.0;
                            let badge = if hz_act == "switch_app" {
                                if ready {
                                    "⇄ 松手 · 切换上个应用"
                                } else {
                                    "← 横滑切换应用 →"
                                }
                            } else if !ready {
                                "← 横滑切换桌面 →"
                            } else if ev.delta_x >= 0.0 {
                                "← 松手 · 上一桌面"
                            } else {
                                "松手 · 下一桌面 →"
                            };
                            if let Some(hb) = &mut self.home_bar_state {
                                hb.window.request_resize_and_move(
                                    HOME_BAR_WIN_W,
                                    HOME_BAR_WIN_H,
                                    hx,
                                    hy,
                                );
                                hb.visual.active = true;
                                hb.visual.wake_hint = false;
                                hb.visual.active_dx = ev.delta_x as f32;
                                hb.visual.active_dy = ((ev.delta_y as f32).min(0.0)) * 0.18;
                                hb.visual.ready = ready;
                                hb.visual.badge_text = badge.into();
                                hb.window.needs_redraw = true;
                            }
                        } else {
                            for slot in &mut self.home_bar_grabs {
                                if slot.hidden_during_drag {
                                    slot.hidden_during_drag = false;
                                    slot.window.needs_redraw = true;
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
            GG_EV_EDGE_GESTURE_HOLD => {
                self.touch_activity();
                if ev.role == GG_EDGE_ROLE_BOTTOM_UP {
                    let hold_act = self.config.edge_gesture.swipe_up_hold_action.clone();
                    let done_lbl = match hold_act.trim().to_ascii_lowercase().as_str() {
                        "quick_ring" => "✓ 已呼出 · 快捷圆环",
                        "toggle_panels" => "✓ 已切换 · 悬浮面板",
                        "show_desktop" => "✓ 已触发 · 显示桌面",
                        _ => "✓ 已呼出 · 应用多窗",
                    };
                    if let Some(hb) = &mut self.home_bar_state {
                        hb.visual.active = false;
                        hb.visual.active_dx = 0.0;
                        hb.visual.active_dy = 0.0;
                        hb.visual.ready = false;
                        hb.visual.hold_triggered = true;
                        hb.visual.badge_text = done_lbl.into();
                        hb.flash_until = Some(Instant::now() + Duration::from_millis(420));
                        hb.window.needs_redraw = true;
                    }
                    self.execute_edge_gesture_action(
                        &hold_act,
                        (ev.global_x, ev.global_y),
                        0.0,
                        conn,
                        qh,
                    );
                }
            }
            GG_EV_EDGE_GESTURE_END | GG_EV_EDGE_GESTURE_CANCEL => {
                let keep_hud_flash = self
                    .home_bar_state
                    .as_ref()
                    .map(|hb| hb.visual.hold_triggered || hb.visual.wake_hint)
                    .unwrap_or(false);
                if let Some(hb) = &mut self.home_bar_state {
                    hb.visual.active = false;
                    hb.visual.active_dx = 0.0;
                    hb.visual.active_dy = 0.0;
                    hb.visual.ready = false;
                    if !keep_hud_flash {
                        hb.visual.badge_text.clear();
                    }
                    hb.window.needs_redraw = true;
                }
                if !keep_hud_flash {
                    for slot in &mut self.home_bar_grabs {
                        if slot.hidden_during_drag {
                            slot.hidden_during_drag = false;
                            slot.window.needs_redraw = true;
                        }
                    }
                }

                if ev.kind == GG_EV_EDGE_GESTURE_END {
                    let hold_fired = (ev.flags & 2) != 0;
                    match ev.role {
                        GG_EDGE_ROLE_BOTTOM_UP => {
                            if !hold_fired && ev.delta_y <= -26.0 {
                                let act = self.config.edge_gesture.swipe_up_action.clone();
                                self.execute_edge_gesture_action(
                                    &act,
                                    (ev.global_x, ev.global_y),
                                    0.0,
                                    conn,
                                    qh,
                                );
                            }
                        }
                        GG_EDGE_ROLE_BOTTOM_HORIZ => {
                            if ev.delta_x.abs() >= 38.0 {
                                let act = self.config.edge_gesture.bottom_horiz_action.clone();
                                self.execute_edge_gesture_action(
                                    &act,
                                    (ev.global_x, ev.global_y),
                                    ev.delta_x,
                                    conn,
                                    qh,
                                );
                            }
                        }
                        _ => {}
                    }
                }
            }
            GG_EV_CONTEXT_CHANGED => {
                if self.settings_state.is_some() {
                    self.refresh_autostart_ui_state();
                }
                self.refresh_platform_context(qh);
            }
            GG_EV_SCREEN_CHANGED => {
                let sw = ev.width.max(320);
                let sh = ev.height.max(240);
                let sc = ev.scale.max(1);
                self.screen_w = sw;
                self.screen_h = sh;
                self.output_scale = sc;
                self.output_phys_w = sw * (sc as u32);
                self.output_phys_h = sh * (sc as u32);
                self.refresh_theme_palette();
                // 屏幕旋转后即使逻辑坐标不变，Cocoa 的坐标原点也可能已改变。
                self.for_each_window_mut(LayerWindow::mark_position_sync_required);

                if let Some(bw) = &self.ball_win {
                    let (bx, by) = self.clamp_ball_pos(bw.pos.target_x, bw.pos.target_y);
                    if let Some(bw_mut) = &mut self.ball_win {
                        bw_mut.request_move(bx, by, conn, qh);
                        bw_mut.needs_redraw = true;
                    }
                }
                if let Some(rs) = &mut self.radial_state {
                    rs.window.needs_redraw = true;
                }
                if let Some(tp) = &self.trackpad_state {
                    let (tx, ty) = self.clamp_rect_pos(
                        tp.window.pos.target_x,
                        tp.window.pos.target_y,
                        tp.window.logical_w as i32,
                        tp.window.logical_h as i32,
                    );
                    if let Some(tp_mut) = &mut self.trackpad_state {
                        tp_mut.window.request_move(tx, ty, conn, qh);
                        tp_mut.window.needs_redraw = true;
                    }
                }
                if let Some(kb) = &self.keyboard_state {
                    let (kx, ky) = self.clamp_keyboard_pos(
                        kb.window.pos.target_x,
                        kb.window.pos.target_y,
                        kb.window.logical_w,
                        kb.window.logical_h,
                    );
                    if let Some(kb_mut) = &mut self.keyboard_state {
                        kb_mut.window.request_move(kx, ky, conn, qh);
                        kb_mut.window.needs_redraw = true;
                    }
                }
                if let Some(ng) = &self.nine_grid_state {
                    let (nx, ny) = self.clamp_keyboard_pos(
                        ng.window.pos.target_x,
                        ng.window.pos.target_y,
                        ng.window.logical_w,
                        ng.window.logical_h,
                    );
                    if let Some(ng_mut) = &mut self.nine_grid_state {
                        ng_mut.window.request_move(nx, ny, conn, qh);
                        ng_mut.window.needs_redraw = true;
                    }
                }
                if let Some(ag) = &self.agent_state {
                    let (ax, ay) = self.clamp_keyboard_pos(
                        ag.window.pos.target_x,
                        ag.window.pos.target_y,
                        ag.window.logical_w,
                        ag.window.logical_h,
                    );
                    if let Some(ag_mut) = &mut self.agent_state {
                        ag_mut.window.request_move(ax, ay, conn, qh);
                        ag_mut.window.needs_redraw = true;
                    }
                }
                if let Some(st) = &self.settings_state {
                    let (sx, sy) = self.clamp_rect_pos(
                        st.window.pos.target_x,
                        st.window.pos.target_y,
                        st.window.logical_w as i32,
                        st.window.logical_h as i32,
                    );
                    if let Some(st_mut) = &mut self.settings_state {
                        st_mut.window.request_move(sx, sy, conn, qh);
                        st_mut.window.needs_redraw = true;
                    }
                }
                self.recompute_settings_layout();
                self.sync_edge_gesture_runtime(qh);
                self.sync_context_ui(qh);
            }
            GG_EV_RIGHT_MOUSE_DOWN => {
                let Some(role) = SurfaceRole::from_u32(ev.role) else {
                    return;
                };
                let Some((wx, wy)) = self.mac_window_origin(role, ev.win_id) else {
                    return;
                };
                match role {
                    SurfaceRole::Trackpad => {
                        self.on_trackpad_right_click(
                            ev.global_x - wx as f64,
                            ev.global_y - wy as f64,
                            qh,
                        );
                    }
                    SurfaceRole::Ball | SurfaceRole::ContextBar => {
                        self.touch_activity();
                        if self.radial_state.is_some() {
                            self.close_radial_menu();
                            self.ball_gesture = BallGesture::Idle;
                        } else {
                            self.ball_gesture = BallGesture::Idle;
                            self.open_radial_menu(qh, true);
                        }
                    }
                    SurfaceRole::Radial => {
                        self.close_radial_menu();
                    }
                    _ => {}
                }
            }
            GG_EV_MOUSE_MOVED => {
                let Some(role) = SurfaceRole::from_u32(ev.role) else {
                    return;
                };
                if role == SurfaceRole::Radial {
                    if let Some(rs) = &mut self.radial_state {
                        if rs.sticky && rs.window.win_id == ev.win_id {
                            let lx = (ev.global_x - rs.window.pos.active_x as f64) as f32;
                            let ly = (ev.global_y - rs.window.pos.active_y as f64) as f32;
                            let next = match rs.layout.hit_test_local(lx, ly, false) {
                                RadialHit::Sector(idx) => Some(idx),
                                RadialHit::Center | RadialHit::Outside => None,
                            };
                            if rs.active_sector != next {
                                rs.active_sector = next;
                                rs.window.needs_redraw = true;
                            }
                        }
                    }
                } else if role == SurfaceRole::ContextBar {
                    if let Some(cb) = &mut self.context_bar_state {
                        if cb.window.win_id == ev.win_id {
                            let lx = ev.global_x - cb.window.pos.active_x as f64;
                            let ly = ev.global_y - cb.window.pos.active_y as f64;
                            let next = match cb.layout.hit_test(lx, ly) {
                                RadialHit::Sector(idx) => Some(idx),
                                RadialHit::Center | RadialHit::Outside => None,
                            };
                            if cb.hovered_idx != next {
                                cb.hovered_idx = next;
                                cb.window.needs_redraw = true;
                            }
                        }
                    }
                } else {
                    if let Some(cb) = &mut self.context_bar_state {
                        if cb.hovered_idx.take().is_some() {
                            cb.window.needs_redraw = true;
                        }
                    }
                }
            }
            GG_EV_SCROLL_WHEEL => {
                let Some(role) = SurfaceRole::from_u32(ev.role) else {
                    return;
                };
                if self.mac_window_origin(role, ev.win_id).is_none() {
                    return;
                }
                let phase_ended = (ev.flags & 1) != 0;
                match role {
                    SurfaceRole::Agent => {
                        let mut cfg_scrolled = false;
                        let mut discrete_keys: Vec<u32> = Vec::new();
                        let mut do_wheel = false;
                        if let Some(ag) = &mut self.agent_state {
                            if let Some(cu) = &mut ag.config_ui {
                                let item_count = cu
                                    .selected_zone(&self.config.agent)
                                    .map(|z| z.items.len())
                                    .unwrap_or(0);
                                if ev.delta_y < -1.5 && item_count > 1 {
                                    cu.list_scroll = (cu.list_scroll + 1).min(item_count - 1);
                                    ag.window.needs_redraw = true;
                                } else if ev.delta_y > 1.5 {
                                    cu.list_scroll = cu.list_scroll.saturating_sub(1);
                                    ag.window.needs_redraw = true;
                                }
                                cfg_scrolled = true;
                            } else {
                                match ag.layout.scroll_mode {
                                    ScrollStripMode::Wheel => {
                                        do_wheel = true;
                                    }
                                    ScrollStripMode::UpDown => {
                                        ag.scroll_detent_acc += -ev.delta_y;
                                        let step_px = 18.0;
                                        while ag.scroll_detent_acc >= step_px {
                                            ag.scroll_detent_acc -= step_px;
                                            discrete_keys.push(KEY_DOWN);
                                        }
                                        while ag.scroll_detent_acc <= -step_px {
                                            ag.scroll_detent_acc += step_px;
                                            discrete_keys.push(KEY_UP);
                                        }
                                    }
                                    ScrollStripMode::Page => {
                                        ag.scroll_detent_acc += -ev.delta_y;
                                        let step_px = 34.0;
                                        while ag.scroll_detent_acc >= step_px {
                                            ag.scroll_detent_acc -= step_px;
                                            discrete_keys.push(KEY_PAGEDOWN);
                                        }
                                        while ag.scroll_detent_acc <= -step_px {
                                            ag.scroll_detent_acc += step_px;
                                            discrete_keys.push(KEY_PAGEUP);
                                        }
                                    }
                                }
                            }
                        }
                        if !cfg_scrolled {
                            if do_wheel && (ev.delta_x.abs() > 0.05 || ev.delta_y.abs() > 0.05) {
                                let ret = (ev.global_x, ev.global_y);
                                self.input_engine.warp_to_target();
                                self.input_engine.scroll(-ev.delta_x * 0.5, -ev.delta_y * 0.5);
                                self.input_engine.warp_to(ret.0, ret.1);
                            }
                            if phase_ended {
                                self.input_engine.scroll_stop();
                            }
                            for kc in discrete_keys {
                                self.input_engine.send_key_chord(conn, 0, kc);
                            }
                        }
                    }
                    SurfaceRole::Trackpad => {
                        if ev.delta_x.abs() > 0.05 || ev.delta_y.abs() > 0.05 {
                            let ret = (ev.global_x, ev.global_y);
                            self.input_engine.warp_to_target();
                            self.input_engine.scroll(-ev.delta_x * 0.5, -ev.delta_y * 0.5);
                            self.input_engine.warp_to(ret.0, ret.1);
                        }
                        if phase_ended {
                            self.input_engine.scroll_stop();
                        }
                    }
                    SurfaceRole::NineGrid => {
                        let mut steps = 0i32;
                        let mut in_left = false;
                        if let Some(ng) = &mut self.nine_grid_state {
                            let lx = ev.global_x - ng.window.pos.active_x as f64;
                            in_left = lx <= ng.layout.left_col_rect.0 + ng.layout.left_col_rect.2 + 4.0;
                            let delta = if ev.delta_x.abs() > ev.delta_y.abs() && !in_left {
                                -ev.delta_x
                            } else {
                                -ev.delta_y
                            };
                            ng.scroll_acc += delta;
                            let step_px = 18.0;
                            while ng.scroll_acc >= step_px {
                                ng.scroll_acc -= step_px;
                                steps += 1;
                            }
                            while ng.scroll_acc <= -step_px {
                                ng.scroll_acc += step_px;
                                steps -= 1;
                            }
                            if phase_ended {
                                ng.scroll_acc = 0.0;
                            }
                        }
                        if steps != 0 {
                            self.on_nine_grid_scroll_steps(steps, in_left);
                        }
                    }
                    SurfaceRole::Settings => {
                        let mut scrolled = false;
                        if let Some(st) = &mut self.settings_state {
                            let lx = ev.global_x - st.window.pos.active_x as f64;
                            st.scroll_acc += -ev.delta_y;
                            let step_px = 18.0;
                            let mut steps = 0i32;
                            while st.scroll_acc >= step_px {
                                st.scroll_acc -= step_px;
                                steps += 1;
                            }
                            while st.scroll_acc <= -step_px {
                                st.scroll_acc += step_px;
                                steps -= 1;
                            }
                            if phase_ended {
                                st.scroll_acc = 0.0;
                            }
                            if steps != 0 {
                                if st.view.nav == SettingsNavTarget::Updates {
                                    if steps > 0 {
                                        st.view.notes_scroll =
                                            st.view.notes_scroll.saturating_add(steps as usize);
                                    } else {
                                        st.view.notes_scroll =
                                            st.view.notes_scroll.saturating_sub((-steps) as usize);
                                    }
                                    scrolled = true;
                                } else if st.view.nav.has_action_editor()
                                    && lx >= st.layout.right_pane_x
                                {
                                    if lx < st.layout.detail_col_x {
                                        if steps > 0 {
                                            st.view.active_scroll = st
                                                .view
                                                .active_scroll
                                                .saturating_add(steps as usize);
                                        } else {
                                            st.view.active_scroll = st
                                                .view
                                                .active_scroll
                                                .saturating_sub((-steps) as usize);
                                        }
                                        scrolled = true;
                                    } else if st.view.right_tab == SettingsRightTab::Library {
                                        if steps > 0 {
                                            st.view.lib_scroll =
                                                st.view.lib_scroll.saturating_add(steps as usize);
                                        } else {
                                            st.view.lib_scroll = st
                                                .view
                                                .lib_scroll
                                                .saturating_sub((-steps) as usize);
                                        }
                                        scrolled = true;
                                    }
                                }
                            }
                        }
                        if scrolled {
                            self.recompute_settings_layout();
                        }
                    }
                    _ => {}
                }
            }
            GG_EV_MOUSE_DOWN => {
                if self.mac_pointer_grab.is_some() {
                    return;
                }
                let Some(role) = SurfaceRole::from_u32(ev.role) else {
                    return;
                };
                let Some((wx, wy)) = self.mac_window_origin(role, ev.win_id) else {
                    return;
                };
                self.mac_deferred_destroy_windows.clear();
                let lx = ev.global_x - wx as f64;
                let ly = ev.global_y - wy as f64;

                match role {
                    SurfaceRole::Ball => {
                        self.mac_pointer_grab = Some(MacPointerGrab::Standard {
                            role,
                            win_id: ev.win_id,
                        });
                        self.on_ball_press(None, lx, ly);
                    }
                    SurfaceRole::Radial => {
                        self.on_radial_tap(lx, ly, conn, qh);
                    }
                    SurfaceRole::Trackpad => {
                        let hit = self
                            .trackpad_state
                            .as_ref()
                            .map(|tp| tp.zones.hit_test(lx, ly))
                            .unwrap_or(TrackpadHit::Background);
                        match hit {
                            TrackpadHit::MainPad => {
                                let _ = self.input_engine.begin_trackpad_capture(
                                    role as u32,
                                    ev.win_id,
                                    ev.global_x,
                                    ev.global_y,
                                );
                                self.mac_pointer_grab = Some(MacPointerGrab::TrackpadMainPad {
                                    win_id: ev.win_id,
                                    virt_lx: lx,
                                    virt_ly: ly,
                                    last_abs_global: (ev.global_x, ev.global_y),
                                });
                            }
                            TrackpadHit::ScrollStrip => {
                                let ret = (ev.global_x, ev.global_y);
                                let warped = self.input_engine.begin_trackpad_capture(
                                    role as u32,
                                    ev.win_id,
                                    ev.global_x,
                                    ev.global_y,
                                );
                                self.mac_pointer_grab = Some(MacPointerGrab::ScrollStrip {
                                    role,
                                    win_id: ev.win_id,
                                    virt_lx: lx,
                                    virt_ly: ly,
                                    last_abs_global: ret,
                                    return_cursor: ret,
                                    warped,
                                });
                            }
                            _ => {
                                self.mac_pointer_grab = Some(MacPointerGrab::Standard {
                                    role,
                                    win_id: ev.win_id,
                                });
                            }
                        }
                        self.on_trackpad_touch_down(-100, lx, ly, conn, qh);
                    }
                    SurfaceRole::Keyboard => {
                        self.mac_pointer_grab = Some(MacPointerGrab::Standard {
                            role,
                            win_id: ev.win_id,
                        });
                        self.on_keyboard_touch_down(-100, lx, ly, conn, qh);
                    }
                    SurfaceRole::NineGrid => {
                        self.mac_pointer_grab = Some(MacPointerGrab::Standard {
                            role,
                            win_id: ev.win_id,
                        });
                        self.on_nine_grid_touch_down(-100, lx, ly, conn, qh);
                    }
                    SurfaceRole::Agent => {
                        let is_wheel_strip = self
                            .agent_state
                            .as_ref()
                            .map(|ag| {
                                ag.config_ui.is_none()
                                    && ag.layout.hit_test(lx, ly) == AgentHit::ScrollStrip
                                    && ag.layout.scroll_mode == ScrollStripMode::Wheel
                            })
                            .unwrap_or(false);
                        if is_wheel_strip {
                            let ret = (ev.global_x, ev.global_y);
                            let warped = self.input_engine.begin_trackpad_capture(
                                role as u32,
                                ev.win_id,
                                ev.global_x,
                                ev.global_y,
                            );
                            self.mac_pointer_grab = Some(MacPointerGrab::ScrollStrip {
                                role,
                                win_id: ev.win_id,
                                virt_lx: lx,
                                virt_ly: ly,
                                last_abs_global: ret,
                                return_cursor: ret,
                                warped,
                            });
                        } else {
                            self.mac_pointer_grab = Some(MacPointerGrab::Standard {
                                role,
                                win_id: ev.win_id,
                            });
                        }
                        self.on_agent_touch_down(-100, lx, ly, conn, qh);
                    }
                    SurfaceRole::Settings => {
                        self.mac_pointer_grab = Some(MacPointerGrab::Standard {
                            role,
                            win_id: ev.win_id,
                        });
                        self.on_settings_touch_down(-100, lx, ly);
                    }
                    SurfaceRole::ContextBar => {
                        let (hit, is_ring) = self
                            .context_bar_state
                            .as_ref()
                            .map(|cb| (Some(cb.layout.hit_test(lx, ly)), cb.layout.is_ring()))
                            .unwrap_or((None, false));
                        let in_ball_mode = (self.quick_ring_open
                            && self.quick_ring_anchor.is_none()
                            && !self.ball_hidden)
                            || (!self.quick_ring_open
                                && !self
                                    .config
                                    .smart_context
                                    .position_mode
                                    .eq_ignore_ascii_case("cursor"));
                        if is_ring && hit == Some(RadialHit::Center) && in_ball_mode {
                            if let Some((bwid, bx, by)) = self
                                .ball_win
                                .as_ref()
                                .map(|bw| (bw.win_id, bw.pos.active_x, bw.pos.active_y))
                            {
                                let blx = ev.global_x - bx as f64;
                                let bly = ev.global_y - by as f64;
                                self.mac_pointer_grab = Some(MacPointerGrab::Standard {
                                    role: SurfaceRole::Ball,
                                    win_id: bwid,
                                });
                                self.on_ball_press_ext(None, blx, bly, true);
                            }
                        } else {
                            self.mac_pointer_grab = Some(MacPointerGrab::Standard {
                                role,
                                win_id: ev.win_id,
                            });
                            self.on_context_bar_touch_down(-100, lx, ly, conn, qh);
                        }
                    }
                    SurfaceRole::SelHandleStart | SurfaceRole::SelHandleEnd => {
                        let is_start = role == SurfaceRole::SelHandleStart;
                        self.touch_activity();
                        if let Some(sh) = &mut self.selection_handles_state {
                            sh.dragging_start = Some(is_start);
                            if is_start {
                                sh.start_win.needs_redraw = true;
                            } else {
                                sh.end_win.needs_redraw = true;
                            }
                            let b = sh.bounds;
                            let (anchor_x, anchor_y, target_x, target_y) = if is_start {
                                (
                                    (b.end_x - 2.0).max(2.0),
                                    b.end_mid_y,
                                    b.start_x,
                                    b.start_mid_y,
                                )
                            } else {
                                (
                                    b.start_x + 2.0,
                                    b.start_mid_y,
                                    b.end_x,
                                    b.end_mid_y,
                                )
                            };
                            if !cfg!(test) {
                                unsafe {
                                    crate::macos::gg_macos_selection_drag_begin(
                                        anchor_x,
                                        anchor_y,
                                        target_x,
                                        target_y,
                                        is_start,
                                    );
                                }
                            }
                            self.mac_pointer_grab = Some(MacPointerGrab::SelectionHandle {
                                is_start,
                                grab_offset_x: lx,
                                grab_offset_y: ly,
                            });
                        }
                    }
                    SurfaceRole::HomeBar | SurfaceRole::HomeBarHud | SurfaceRole::CursorBeacon => {}
                }
            }
            GG_EV_MOUSE_DRAGGED => {
                let is_abs_touch = (ev.flags & 1) != 0;
                match self.mac_pointer_grab {
                    Some(MacPointerGrab::Standard { role, win_id }) => {
                        let Some((wx, wy)) = self.mac_window_origin(role, win_id) else {
                            return;
                        };
                        let lx = ev.global_x - wx as f64;
                        let ly = ev.global_y - wy as f64;
                        match role {
                            SurfaceRole::Ball => self.on_ball_motion(None, lx, ly, conn, qh),
                            SurfaceRole::Trackpad => {
                                self.on_trackpad_touch_motion(-100, lx, ly, conn, qh)
                            }
                            SurfaceRole::Keyboard => {
                                self.on_keyboard_touch_motion(-100, lx, ly, conn, qh)
                            }
                            SurfaceRole::NineGrid => {
                                self.on_nine_grid_touch_motion(-100, lx, ly, conn, qh)
                            }
                            SurfaceRole::Agent => {
                                self.on_agent_touch_motion(-100, lx, ly, conn, qh)
                            }
                            SurfaceRole::Settings => {
                                self.on_settings_touch_motion(-100, lx, ly, conn, qh)
                            }
                            SurfaceRole::ContextBar => {
                                self.on_context_bar_touch_motion(-100, lx, ly)
                            }
                            SurfaceRole::Radial
                            | SurfaceRole::SelHandleStart
                            | SurfaceRole::SelHandleEnd
                            | SurfaceRole::HomeBar
                            | SurfaceRole::HomeBarHud
                            | SurfaceRole::CursorBeacon => {}
                        }
                    }
                    Some(MacPointerGrab::TrackpadMainPad {
                        win_id,
                        mut virt_lx,
                        mut virt_ly,
                        mut last_abs_global,
                    }) => {
                        if self.mac_window_origin(SurfaceRole::Trackpad, win_id).is_none() {
                            return;
                        }
                        let (raw_dx, raw_dy) = if is_abs_touch {
                            let d = (
                                ev.global_x - last_abs_global.0,
                                ev.global_y - last_abs_global.1,
                            );
                            last_abs_global = (ev.global_x, ev.global_y);
                            d
                        } else {
                            (ev.delta_x, ev.delta_y)
                        };
                        virt_lx += raw_dx;
                        virt_ly += raw_dy;
                        self.mac_pointer_grab = Some(MacPointerGrab::TrackpadMainPad {
                            win_id,
                            virt_lx,
                            virt_ly,
                            last_abs_global,
                        });
                        self.on_trackpad_touch_motion(-100, virt_lx, virt_ly, conn, qh);
                    }
                    Some(MacPointerGrab::ScrollStrip {
                        role,
                        win_id,
                        virt_lx,
                        mut virt_ly,
                        mut last_abs_global,
                        return_cursor,
                        warped,
                    }) => {
                        if self.mac_window_origin(role, win_id).is_none() {
                            return;
                        }
                        let raw_dy = if is_abs_touch {
                            let dy = ev.global_y - last_abs_global.1;
                            last_abs_global = (ev.global_x, ev.global_y);
                            dy
                        } else {
                            ev.delta_y
                        };
                        virt_ly += raw_dy;
                        self.mac_pointer_grab = Some(MacPointerGrab::ScrollStrip {
                            role,
                            win_id,
                            virt_lx,
                            virt_ly,
                            last_abs_global,
                            return_cursor,
                            warped,
                        });
                        match role {
                            SurfaceRole::Trackpad => {
                                self.on_trackpad_touch_motion(-100, virt_lx, virt_ly, conn, qh);
                            }
                            SurfaceRole::Agent => {
                                self.on_agent_touch_motion(-100, virt_lx, virt_ly, conn, qh);
                            }
                            _ => {}
                        }
                    }
                    Some(MacPointerGrab::SelectionHandle {
                        is_start,
                        grab_offset_x,
                        grab_offset_y,
                    }) => {
                        let raw_wx = (ev.global_x - grab_offset_x).round() as i32;
                        let raw_wy = (ev.global_y - grab_offset_y).round() as i32;
                        let (cx, cy) = self.clamp_handle_origin(raw_wx, raw_wy);
                        if let Some(sh) = &mut self.selection_handles_state {
                            if is_start {
                                sh.start_win.request_move(cx, cy, conn, qh);
                            } else {
                                sh.end_win.request_move(cx, cy, conn, qh);
                            }
                        }
                        let (tip_x, tip_y) =
                            selection_handle_tip_from_window(cx as f64, cy as f64, is_start);
                        let text_y = (tip_y - 9.0).max(4.0);
                        if !cfg!(test) {
                            unsafe {
                                crate::macos::gg_macos_selection_drag_move(
                                    tip_x, text_y, is_start,
                                );
                            }
                        }
                    }
                    None => {}
                }
            }
            GG_EV_MOUSE_UP => {
                let Some(grab) = self.mac_pointer_grab.take() else {
                    return;
                };
                if self.mac_direct_touches.is_empty() {
                    self.mac_deferred_destroy_windows.clear();
                }
                self.input_engine.end_trackpad_capture();
                match grab {
                    MacPointerGrab::Standard { role, .. } => match role {
                        SurfaceRole::Ball => {
                            // AppKit may coalesce the last drag, especially on a fast flick.
                            if matches!(self.ball_gesture, BallGesture::RadialHold { .. }) {
                                if let Some(bw) = &self.ball_win {
                                    let lx = ev.global_x - bw.pos.active_x as f64;
                                    let ly = ev.global_y - bw.pos.active_y as f64;
                                    self.on_ball_motion(None, lx, ly, conn, qh);
                                }
                            }
                            self.on_ball_release(None, conn, qh);
                        }
                        SurfaceRole::Trackpad => {
                            if let Some(tp) = &self.trackpad_state {
                                // AppKit 可能合并最后一次移动，松手坐标也要检查是否滑出快捷键。
                                if tp
                                    .touches
                                    .get(&-100)
                                    .is_some_and(|p| p.zone.is_shortcut())
                                {
                                    let lx = ev.global_x - tp.window.pos.active_x as f64;
                                    let ly = ev.global_y - tp.window.pos.active_y as f64;
                                    self.on_trackpad_touch_motion(-100, lx, ly, conn, qh);
                                }
                            }
                            self.on_trackpad_touch_up(-100, conn, qh);
                        }
                        SurfaceRole::Keyboard => self.on_keyboard_touch_up(-100, qh),
                        SurfaceRole::NineGrid => self.on_nine_grid_touch_up(-100, conn, qh),
                        SurfaceRole::Agent => self.on_agent_touch_up(-100, conn, qh),
                        SurfaceRole::Settings => {
                            self.on_settings_touch_up(-100, Some(ev.global_x), conn, qh)
                        }
                        SurfaceRole::ContextBar => self.on_context_bar_touch_up(-100, conn, qh),
                        SurfaceRole::Radial
                        | SurfaceRole::SelHandleStart
                        | SurfaceRole::SelHandleEnd
                        | SurfaceRole::HomeBar
                        | SurfaceRole::HomeBarHud
                        | SurfaceRole::CursorBeacon => {}
                    },
                    MacPointerGrab::TrackpadMainPad { .. } => {
                        self.on_trackpad_touch_up(-100, conn, qh);
                    }
                    MacPointerGrab::ScrollStrip {
                        role,
                        return_cursor,
                        warped,
                        ..
                    } => {
                        match role {
                            SurfaceRole::Trackpad => self.on_trackpad_touch_up(-100, conn, qh),
                            SurfaceRole::Agent => self.on_agent_touch_up(-100, conn, qh),
                            _ => {}
                        }
                        if warped {
                            self.input_engine.warp_to(return_cursor.0, return_cursor.1);
                        }
                    }
                    MacPointerGrab::SelectionHandle { is_start, .. } => {
                        let mut final_tip = None;
                        if let Some(sh) = &mut self.selection_handles_state {
                            sh.dragging_start = None;
                            let win = if is_start {
                                sh.start_win.needs_redraw = true;
                                &sh.start_win
                            } else {
                                sh.end_win.needs_redraw = true;
                                &sh.end_win
                            };
                            final_tip = Some(selection_handle_tip_from_window(
                                win.pos.target_x as f64,
                                win.pos.target_y as f64,
                                is_start,
                            ));
                        }
                        if let Some((tip_x, tip_y)) = final_tip {
                            if !cfg!(test) {
                                unsafe {
                                    crate::macos::gg_macos_selection_drag_end(
                                        tip_x,
                                        (tip_y - 9.0).max(4.0),
                                        is_start,
                                    );
                                }
                            }
                        }
                        self.refresh_platform_context(qh);
                        self.pending_context_refresh_at =
                            Some(Instant::now() + Duration::from_millis(85));
                    }
                }
            }
            _ => {}
        }
    }
}

// ====================== Wayland Dispatch 实现 ======================

#[cfg(target_os = "linux")]
mod wayland_dispatch {
use super::*;

impl Dispatch<wl_registry::WlRegistry, ()> for AppState {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
        {
            match interface.as_str() {
                "wl_compositor" => {
                    state.compositor =
                        Some(registry.bind::<wl_compositor::WlCompositor, _, _>(
                            name,
                            version.min(5),
                            qh,
                            (),
                        ));
                }
                "wl_shm" => {
                    state.shm =
                        Some(registry.bind::<wl_shm::WlShm, _, _>(name, version.min(1), qh, ()));
                }
                "wl_seat" => {
                    if state.seat.is_none() {
                        state.seat = Some(registry.bind::<wl_seat::WlSeat, _, _>(
                            name,
                            version.min(7),
                            qh,
                            (),
                        ));
                    }
                }
                "wl_output" => {
                    if state.output.is_none() {
                        let out = registry.bind::<wl_output::WlOutput, _, _>(
                            name,
                            version.min(4),
                            qh,
                            (),
                        );
                        if let Some(mgr) = &state.xdg_output_mgr {
                            state.xdg_output = Some(mgr.get_xdg_output(&out, qh, ()));
                        }
                        state.output = Some(out);
                    }
                }
                "zxdg_output_manager_v1" => {
                    let mgr = registry.bind::<ZxdgOutputManagerV1, _, _>(
                        name,
                        version.min(3),
                        qh,
                        (),
                    );
                    if let Some(out) = &state.output {
                        state.xdg_output = Some(mgr.get_xdg_output(out, qh, ()));
                    }
                    state.xdg_output_mgr = Some(mgr);
                }
                "zwlr_layer_shell_v1" => {
                    state.layer_shell =
                        Some(registry.bind::<ZwlrLayerShellV1, _, _>(name, version.min(4), qh, ()));
                }
                "zwlr_virtual_pointer_manager_v1" => {
                    state.vpointer_mgr = Some(
                        registry.bind::<ZwlrVirtualPointerManagerV1, _, _>(
                            name,
                            version.min(2),
                            qh,
                            (),
                        ),
                    );
                }
                "zwp_virtual_keyboard_manager_v1" => {
                    state.vkeyboard_mgr = Some(
                        registry.bind::<ZwpVirtualKeyboardManagerV1, _, _>(
                            name,
                            version.min(1),
                            qh,
                            (),
                        ),
                    );
                }
                _ => {}
            }
        }
    }
}

impl Dispatch<wl_output::WlOutput, ()> for AppState {
    fn event(
        state: &mut Self,
        _: &wl_output::WlOutput,
        event: wl_output::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_output::Event::Mode { width, height, .. } => {
                if width > 0 && height > 0 {
                    state.output_phys_w = width as u32;
                    state.output_phys_h = height as u32;
                    if state.xdg_output.is_none() {
                        state.update_logical_screen_size();
                    }
                }
            }
            wl_output::Event::Scale { factor } => {
                if factor >= 1 {
                    state.output_scale = factor;
                    if state.xdg_output.is_none() {
                        state.update_logical_screen_size();
                    }
                    if let Some(bw) = &mut state.ball_win {
                        bw.needs_redraw = true;
                    }
                    if let Some(rs) = &mut state.radial_state {
                        rs.window.needs_redraw = true;
                    }
                    if let Some(tp) = &mut state.trackpad_state {
                        tp.window.needs_redraw = true;
                    }
                    if let Some(kb) = &mut state.keyboard_state {
                        kb.window.needs_redraw = true;
                    }
                    if let Some(ng) = &mut state.nine_grid_state {
                        ng.window.needs_redraw = true;
                    }
                    if let Some(ag) = &mut state.agent_state {
                        ag.window.needs_redraw = true;
                    }
                    if let Some(st) = &mut state.settings_state {
                        st.window.needs_redraw = true;
                    }
                    if let Some(cb) = &mut state.context_bar_state {
                        cb.window.needs_redraw = true;
                    }
                    if let Some(sh) = &mut state.selection_handles_state {
                        sh.start_win.needs_redraw = true;
                        sh.end_win.needs_redraw = true;
                    }
                    if let Some(cb) = &mut state.cursor_beacon_state {
                        cb.window.needs_redraw = true;
                    }
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<ZxdgOutputManagerV1, ()> for AppState {
    fn event(
        _: &mut Self,
        _: &ZxdgOutputManagerV1,
        _: wayland_protocols::xdg::xdg_output::zv1::client::zxdg_output_manager_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZxdgOutputV1, ()> for AppState {
    fn event(
        state: &mut Self,
        _: &ZxdgOutputV1,
        event: zxdg_output_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zxdg_output_v1::Event::LogicalPosition { x, y } => {
                state.output_x = x;
                state.output_y = y;
            }
            zxdg_output_v1::Event::LogicalSize { width, height } => {
                if width > 0 && height > 0 {
                    state.screen_w = width as u32;
                    state.screen_h = height as u32;
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for AppState {
    fn event(
        state: &mut Self,
        seat: &wl_seat::WlSeat,
        event: wl_seat::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(caps),
        } = event
        {
            if caps.contains(wl_seat::Capability::Touch) && state.wl_touch.is_none() {
                state.wl_touch = Some(seat.get_touch(qh, ()));
            }
            if caps.contains(wl_seat::Capability::Pointer) && state.wl_pointer.is_none() {
                state.wl_pointer = Some(seat.get_pointer(qh, ()));
            }
        }
    }
}

impl Dispatch<ZwlrLayerSurfaceV1, SurfaceRole> for AppState {
    fn event(
        state: &mut Self,
        layer_surface: &ZwlrLayerSurfaceV1,
        event: zwlr_layer_surface_v1::Event,
        role: &SurfaceRole,
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_layer_surface_v1::Event::Configure {
                serial,
                width,
                height,
            } => {
                layer_surface.ack_configure(serial);
                match role {
                    SurfaceRole::Ball => {
                        if let Some(bw) = &mut state.ball_win {
                            if width > 0 {
                                bw.logical_w = width;
                            }
                            if height > 0 {
                                bw.logical_h = height;
                            }
                            bw.configured = true;
                            bw.needs_redraw = true;
                        }
                    }
                    SurfaceRole::Radial => {
                        if let Some(rs) = &mut state.radial_state {
                            if rs.window.layer_surface.id() == layer_surface.id() {
                                if width > 0 {
                                    rs.window.logical_w = width;
                                }
                                if height > 0 {
                                    rs.window.logical_h = height;
                                }
                                rs.window.configured = true;
                                rs.window.needs_redraw = true;
                            }
                        }
                    }
                    SurfaceRole::Trackpad => {
                        if let Some(tp) = &mut state.trackpad_state {
                            if tp.window.layer_surface.id() == layer_surface.id() {
                                tp.window.configure_inflight = false;
                                if width > 0 {
                                    tp.window.logical_w = width;
                                }
                                if height > 0 {
                                    tp.window.logical_h = height;
                                }
                                tp.window.configured = true;
                                tp.window.needs_redraw = true;
                            }
                        }
                    }
                    SurfaceRole::Keyboard => {
                        if let Some(kb) = &mut state.keyboard_state {
                            if kb.window.layer_surface.id() == layer_surface.id() {
                                kb.window.configure_inflight = false;
                                if width > 0 {
                                    kb.window.logical_w = width;
                                }
                                if height > 0 {
                                    kb.window.logical_h = height;
                                }
                                kb.window.configured = true;
                                kb.window.needs_redraw = true;
                            }
                        }
                    }
                    SurfaceRole::NineGrid => {
                        if let Some(ng) = &mut state.nine_grid_state {
                            if ng.window.layer_surface.id() == layer_surface.id() {
                                ng.window.configure_inflight = false;
                                if width > 0 {
                                    ng.window.logical_w = width;
                                }
                                if height > 0 {
                                    ng.window.logical_h = height;
                                }
                                ng.window.configured = true;
                                ng.window.needs_redraw = true;
                            }
                        }
                    }
                    SurfaceRole::Agent => {
                        if let Some(ag) = &mut state.agent_state {
                            if ag.window.layer_surface.id() == layer_surface.id() {
                                ag.window.configure_inflight = false;
                                if width > 0 {
                                    ag.window.logical_w = width;
                                }
                                if height > 0 {
                                    ag.window.logical_h = height;
                                }
                                ag.window.configured = true;
                                ag.window.needs_redraw = true;
                            }
                        }
                    }
                    SurfaceRole::Settings => {
                        if let Some(st) = &mut state.settings_state {
                            if st.window.layer_surface.id() == layer_surface.id() {
                                st.window.configure_inflight = false;
                                if width > 0 {
                                    st.window.logical_w = width;
                                }
                                if height > 0 {
                                    st.window.logical_h = height;
                                }
                                st.window.configured = true;
                                st.window.needs_redraw = true;
                            }
                        }
                    }
                    SurfaceRole::ContextBar => {
                        if let Some(cb) = &mut state.context_bar_state {
                            if cb.window.layer_surface.id() == layer_surface.id() {
                                cb.window.configure_inflight = false;
                                if width > 0 {
                                    cb.window.logical_w = width;
                                }
                                if height > 0 {
                                    cb.window.logical_h = height;
                                }
                                cb.window.configured = true;
                                cb.window.needs_redraw = true;
                            }
                        }
                    }
                    SurfaceRole::SelHandleStart => {
                        if let Some(sh) = &mut state.selection_handles_state {
                            if sh.start_win.layer_surface.id() == layer_surface.id() {
                                sh.start_win.configure_inflight = false;
                                if width > 0 {
                                    sh.start_win.logical_w = width;
                                }
                                if height > 0 {
                                    sh.start_win.logical_h = height;
                                }
                                sh.start_win.configured = true;
                                sh.start_win.needs_redraw = true;
                            }
                        }
                    }
                    SurfaceRole::SelHandleEnd => {
                        if let Some(sh) = &mut state.selection_handles_state {
                            if sh.end_win.layer_surface.id() == layer_surface.id() {
                                sh.end_win.configure_inflight = false;
                                if width > 0 {
                                    sh.end_win.logical_w = width;
                                }
                                if height > 0 {
                                    sh.end_win.logical_h = height;
                                }
                                sh.end_win.configured = true;
                                sh.end_win.needs_redraw = true;
                            }
                        }
                    }
                    SurfaceRole::HomeBar | SurfaceRole::HomeBarHud => {}
                    SurfaceRole::CursorBeacon => {
                        if let Some(cb) = &mut state.cursor_beacon_state {
                            if cb.window.layer_surface.id() == layer_surface.id() {
                                cb.window.configure_inflight = false;
                                if width > 0 {
                                    cb.window.logical_w = width;
                                }
                                if height > 0 {
                                    cb.window.logical_h = height;
                                }
                                cb.window.configured = true;
                                cb.window.needs_redraw = true;
                            }
                        }
                    }
                }
                state.render_dirty_surfaces(qh);
                if *role == SurfaceRole::Trackpad {
                    if let Some(tp) = &mut state.trackpad_state {
                        if tp.window.layer_surface.id() == layer_surface.id() {
                            tp.window.flush_chained_resize_after_configure();
                        }
                    }
                } else if *role == SurfaceRole::Keyboard {
                    if let Some(kb) = &mut state.keyboard_state {
                        if kb.window.layer_surface.id() == layer_surface.id() {
                            kb.window.flush_chained_resize_after_configure();
                        }
                    }
                } else if *role == SurfaceRole::NineGrid {
                    if let Some(ng) = &mut state.nine_grid_state {
                        if ng.window.layer_surface.id() == layer_surface.id() {
                            ng.window.flush_chained_resize_after_configure();
                        }
                    }
                } else if *role == SurfaceRole::Agent {
                    if let Some(ag) = &mut state.agent_state {
                        if ag.window.layer_surface.id() == layer_surface.id() {
                            ag.window.flush_chained_resize_after_configure();
                        }
                    }
                }
            }
            zwlr_layer_surface_v1::Event::Closed => {
                if *role == SurfaceRole::Ball {
                    state.running = false;
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_callback::WlCallback, CallbackData> for AppState {
    fn event(
        state: &mut Self,
        _: &wl_callback::WlCallback,
        event: wl_callback::Event,
        data: &CallbackData,
        conn: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_callback::Event::Done { .. } = event {
            match *data {
                CallbackData::PosSync { role, x, y } => {
                    let target_win = match role {
                        SurfaceRole::Ball => state.ball_win.as_mut(),
                        SurfaceRole::Radial => state.radial_state.as_mut().map(|r| &mut r.window),
                        SurfaceRole::Trackpad => {
                            state.trackpad_state.as_mut().map(|t| &mut t.window)
                        }
                        SurfaceRole::Keyboard => {
                            state.keyboard_state.as_mut().map(|k| &mut k.window)
                        }
                        SurfaceRole::NineGrid => {
                            state.nine_grid_state.as_mut().map(|n| &mut n.window)
                        }
                        SurfaceRole::Agent => state.agent_state.as_mut().map(|a| &mut a.window),
                        SurfaceRole::Settings => {
                            state.settings_state.as_mut().map(|st| &mut st.window)
                        }
                        SurfaceRole::ContextBar => {
                            state.context_bar_state.as_mut().map(|cb| &mut cb.window)
                        }
                        SurfaceRole::SelHandleStart => {
                            state.selection_handles_state.as_mut().map(|sh| &mut sh.start_win)
                        }
                        SurfaceRole::SelHandleEnd => {
                            state.selection_handles_state.as_mut().map(|sh| &mut sh.end_win)
                        }
                        SurfaceRole::HomeBar => {
                            state.home_bar_grabs.first_mut().map(|s| &mut s.window)
                        }
                        SurfaceRole::HomeBarHud => {
                            state.home_bar_state.as_mut().map(|hb| &mut hb.window)
                        }
                        SurfaceRole::CursorBeacon => {
                            state.cursor_beacon_state.as_mut().map(|cb| &mut cb.window)
                        }
                    };
                    let _ = (conn, qh);
                    if let Some(win) = target_win {
                        win.pos.active_x = x;
                        win.pos.active_y = y;
                        win.pos.sync_inflight = false;
                    }
                }
            }
        }
    }
}

impl Dispatch<wl_buffer::WlBuffer, (SurfaceRole, usize)> for AppState {
    fn event(
        state: &mut Self,
        _: &wl_buffer::WlBuffer,
        event: wl_buffer::Event,
        (role, slot_id): &(SurfaceRole, usize),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_buffer::Event::Release = event {
            match role {
                SurfaceRole::Ball => {
                    if let Some(bw) = &mut state.ball_win {
                        bw.mark_buffer_released(*slot_id);
                    }
                }
                SurfaceRole::Radial => {
                    if let Some(rs) = &mut state.radial_state {
                        rs.window.mark_buffer_released(*slot_id);
                    }
                }
                SurfaceRole::Trackpad => {
                    if let Some(tp) = &mut state.trackpad_state {
                        tp.window.mark_buffer_released(*slot_id);
                    }
                }
                SurfaceRole::Keyboard => {
                    if let Some(kb) = &mut state.keyboard_state {
                        kb.window.mark_buffer_released(*slot_id);
                    }
                }
                SurfaceRole::NineGrid => {
                    if let Some(ng) = &mut state.nine_grid_state {
                        ng.window.mark_buffer_released(*slot_id);
                    }
                }
                SurfaceRole::Agent => {
                    if let Some(ag) = &mut state.agent_state {
                        ag.window.mark_buffer_released(*slot_id);
                    }
                }
                SurfaceRole::Settings => {
                    if let Some(st) = &mut state.settings_state {
                        st.window.mark_buffer_released(*slot_id);
                    }
                }
                SurfaceRole::ContextBar => {
                    if let Some(cb) = &mut state.context_bar_state {
                        cb.window.mark_buffer_released(*slot_id);
                    }
                }
                SurfaceRole::SelHandleStart => {
                    if let Some(sh) = &mut state.selection_handles_state {
                        sh.start_win.mark_buffer_released(*slot_id);
                    }
                }
                SurfaceRole::SelHandleEnd => {
                    if let Some(sh) = &mut state.selection_handles_state {
                        sh.end_win.mark_buffer_released(*slot_id);
                    }
                }
                SurfaceRole::HomeBar => {
                    for slot in &mut state.home_bar_grabs {
                        slot.window.mark_buffer_released(*slot_id);
                    }
                }
                SurfaceRole::HomeBarHud => {
                    if let Some(hb) = &mut state.home_bar_state {
                        hb.window.mark_buffer_released(*slot_id);
                    }
                }
                SurfaceRole::CursorBeacon => {
                    if let Some(cb) = &mut state.cursor_beacon_state {
                        cb.window.mark_buffer_released(*slot_id);
                    }
                }
            }
        }
    }
}

impl Dispatch<wl_touch::WlTouch, ()> for AppState {
    fn event(
        state: &mut Self,
        _: &wl_touch::WlTouch,
        event: wl_touch::Event,
        _: &(),
        conn: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        match event {
            wl_touch::Event::Down {
                surface, id, x, y, ..
            } => {
                let role = surface.data::<SurfaceRole>().copied();
                match role {
                    Some(SurfaceRole::Ball) => state.on_ball_press(Some(id), x, y),
                    Some(SurfaceRole::Radial) => state.on_radial_tap(x, y, conn, qh),
                    Some(SurfaceRole::Trackpad) => {
                        state.on_trackpad_touch_down(id, x, y, conn, qh)
                    }
                    Some(SurfaceRole::Keyboard) => {
                        state.on_keyboard_touch_down(id, x, y, conn, qh)
                    }
                    Some(SurfaceRole::NineGrid) => {
                        state.on_nine_grid_touch_down(id, x, y, conn, qh)
                    }
                    Some(SurfaceRole::Agent) => {
                        state.on_agent_touch_down(id, x, y, conn, qh)
                    }
                    Some(SurfaceRole::Settings) => {
                        state.on_settings_touch_down(id, x, y)
                    }
                    Some(SurfaceRole::ContextBar) => {
                        state.on_context_bar_touch_down(id, x, y, conn, qh)
                    }
                    Some(
                        SurfaceRole::SelHandleStart
                        | SurfaceRole::SelHandleEnd
                        | SurfaceRole::HomeBar
                        | SurfaceRole::HomeBarHud
                        | SurfaceRole::CursorBeacon,
                    )
                    | None => {}
                }
            }
            wl_touch::Event::Motion { id, x, y, .. } => {
                // 判断该 touch id 属于悬浮球、虚拟触控板、虚拟键盘还是 Agent 键盘
                let is_ball_touch = match &state.ball_gesture {
                    BallGesture::Pressed {
                        touch_id: Some(tid),
                        ..
                    }
                    | BallGesture::Dragging {
                        touch_id: Some(tid),
                        ..
                    }
                    | BallGesture::RadialHold {
                        touch_id: Some(tid),
                        ..
                    } => *tid == id,
                    _ => false,
                };
                if is_ball_touch {
                    state.on_ball_motion(Some(id), x, y, conn, qh);
                } else if state
                    .trackpad_state
                    .as_ref()
                    .map(|t| t.touches.contains_key(&id))
                    .unwrap_or(false)
                {
                    state.on_trackpad_touch_motion(id, x, y, conn, qh);
                } else if state
                    .keyboard_state
                    .as_ref()
                    .map(|k| k.touches.contains_key(&id))
                    .unwrap_or(false)
                {
                    state.on_keyboard_touch_motion(id, x, y, conn, qh);
                } else if state
                    .nine_grid_state
                    .as_ref()
                    .map(|n| n.touches.contains_key(&id))
                    .unwrap_or(false)
                {
                    state.on_nine_grid_touch_motion(id, x, y, conn, qh);
                } else if state
                    .agent_state
                    .as_ref()
                    .map(|a| a.touches.contains_key(&id))
                    .unwrap_or(false)
                {
                    state.on_agent_touch_motion(id, x, y, conn, qh);
                } else if state
                    .settings_state
                    .as_ref()
                    .map(|s| s.touches.contains_key(&id))
                    .unwrap_or(false)
                {
                    state.on_settings_touch_motion(id, x, y, conn, qh);
                } else if state
                    .context_bar_state
                    .as_ref()
                    .map(|cb| cb.touches.contains_key(&id))
                    .unwrap_or(false)
                {
                    state.on_context_bar_touch_motion(id, x, y);
                }
            }
            wl_touch::Event::Up { id, .. } => {
                let is_ball_touch = match &state.ball_gesture {
                    BallGesture::Pressed {
                        touch_id: Some(tid),
                        ..
                    }
                    | BallGesture::Dragging {
                        touch_id: Some(tid),
                        ..
                    }
                    | BallGesture::RadialHold {
                        touch_id: Some(tid),
                        ..
                    } => *tid == id,
                    _ => false,
                };
                if is_ball_touch {
                    state.on_ball_release(Some(id), conn, qh);
                } else if state
                    .trackpad_state
                    .as_ref()
                    .map(|t| t.touches.contains_key(&id))
                    .unwrap_or(false)
                {
                    state.on_trackpad_touch_up(id, conn, qh);
                } else if state
                    .keyboard_state
                    .as_ref()
                    .map(|k| k.touches.contains_key(&id))
                    .unwrap_or(false)
                {
                    state.on_keyboard_touch_up(id, qh);
                } else if state
                    .nine_grid_state
                    .as_ref()
                    .map(|n| n.touches.contains_key(&id))
                    .unwrap_or(false)
                {
                    state.on_nine_grid_touch_up(id, conn, qh);
                } else if state
                    .agent_state
                    .as_ref()
                    .map(|a| a.touches.contains_key(&id))
                    .unwrap_or(false)
                {
                    state.on_agent_touch_up(id, conn, qh);
                } else if state
                    .settings_state
                    .as_ref()
                    .map(|s| s.touches.contains_key(&id))
                    .unwrap_or(false)
                {
                    state.on_settings_touch_up(id, None, conn, qh);
                } else if state
                    .context_bar_state
                    .as_ref()
                    .map(|cb| cb.touches.contains_key(&id))
                    .unwrap_or(false)
                {
                    state.on_context_bar_touch_up(id, conn, qh);
                }
            }
            wl_touch::Event::Cancel => {
                state.ball_press_from_ring_hub = false;
                state.ball_gesture = BallGesture::Idle;
                state.close_radial_menu();
                state.release_trackpad_voice(Some(conn));
                if state.trackpad_state.as_ref().is_some_and(|tp| {
                    tp.touches.values().any(TrackpadTouchPoint::is_drag_contact)
                }) {
                    state.interrupt_drag_lock(qh);
                }
                let mut pad_had_fingers = false;
                if let Some(tp) = &mut state.trackpad_state {
                    pad_had_fingers = tp
                        .touches
                        .values()
                        .any(|p| p.zone == TrackpadHit::MainPad);
                    tp.touches.clear();
                    tp.touch_indicator = None;
                    tp.two_finger_gesture = false;
                    tp.double_tap_dragging = false;
                    tp.header_grab = None;
                    tp.resize_grab = None;
                    tp.btn_left_finger_held = false;
                    tp.window.needs_redraw = true;
                }
                if pad_had_fingers {
                    state.on_trackpad_pad_fingers_idle(Instant::now(), qh);
                }
                state.on_keyboard_touch_cancel();
                state.on_nine_grid_touch_cancel();
                state.on_agent_touch_cancel(conn);
                state.on_settings_touch_cancel();
                state.on_context_bar_touch_cancel(conn);
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_pointer::WlPointer, ()> for AppState {
    fn event(
        state: &mut Self,
        _: &wl_pointer::WlPointer,
        event: wl_pointer::Event,
        _: &(),
        conn: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        match event {
            wl_pointer::Event::Enter {
                surface,
                surface_x,
                surface_y,
                ..
            } => {
                if !state.pointer_left_down {
                    state.pointer_surface = surface.data::<SurfaceRole>().copied();
                    state.pointer_lx = surface_x;
                    state.pointer_ly = surface_y;
                }
            }
            wl_pointer::Event::Leave { .. } => {
                if !state.pointer_left_down {
                    state.pointer_surface = None;
                }
            }
            wl_pointer::Event::Motion {
                surface_x,
                surface_y,
                ..
            } => {
                state.pointer_lx = surface_x;
                state.pointer_ly = surface_y;
                if state.pointer_left_down {
                    match state.pointer_surface {
                        Some(SurfaceRole::Ball) => {
                            state.on_ball_motion(None, surface_x, surface_y, conn, qh);
                        }
                        Some(SurfaceRole::Trackpad) => {
                            state.on_trackpad_touch_motion(-100, surface_x, surface_y, conn, qh);
                        }
                        Some(SurfaceRole::Keyboard) => {
                            state.on_keyboard_touch_motion(-100, surface_x, surface_y, conn, qh);
                        }
                        Some(SurfaceRole::NineGrid) => {
                            state.on_nine_grid_touch_motion(-100, surface_x, surface_y, conn, qh);
                        }
                        Some(SurfaceRole::Agent) => {
                            state.on_agent_touch_motion(-100, surface_x, surface_y, conn, qh);
                        }
                        Some(SurfaceRole::Settings) => {
                            state.on_settings_touch_motion(-100, surface_x, surface_y, conn, qh);
                        }
                        Some(SurfaceRole::ContextBar) => {
                            state.on_context_bar_touch_motion(-100, surface_x, surface_y);
                        }
                        _ => {}
                    }
                }
            }
            wl_pointer::Event::Button {
                button,
                state: WEnum::Value(bstate),
                ..
            } => {
                if button == BTN_RIGHT
                    && bstate == wl_pointer::ButtonState::Pressed
                    && state.pointer_surface == Some(SurfaceRole::Trackpad)
                {
                    state.on_trackpad_right_click(state.pointer_lx, state.pointer_ly, qh);
                } else if button == BTN_LEFT {
                    let lx = state.pointer_lx;
                    let ly = state.pointer_ly;
                    match bstate {
                        wl_pointer::ButtonState::Pressed => {
                            state.pointer_left_down = true;
                            match state.pointer_surface {
                                Some(SurfaceRole::Ball) => state.on_ball_press(None, lx, ly),
                                Some(SurfaceRole::Radial) => state.on_radial_tap(lx, ly, conn, qh),
                                Some(SurfaceRole::Trackpad) => {
                                    // 仅允许鼠标拖动触控板标题栏或点按钮，避免鼠标自己驱动自己产生反馈环
                                    if let Some(tp) = &state.trackpad_state {
                                        let hit = tp.zones.hit_test(lx, ly);
                                        if hit != TrackpadHit::MainPad {
                                            state.on_trackpad_touch_down(-100, lx, ly, conn, qh);
                                        }
                                    }
                                }
                                Some(SurfaceRole::Keyboard) => {
                                    state.on_keyboard_touch_down(-100, lx, ly, conn, qh);
                                }
                                Some(SurfaceRole::NineGrid) => {
                                    state.on_nine_grid_touch_down(-100, lx, ly, conn, qh);
                                }
                                Some(SurfaceRole::Agent) => {
                                    state.on_agent_touch_down(-100, lx, ly, conn, qh);
                                }
                                Some(SurfaceRole::Settings) => {
                                    state.on_settings_touch_down(-100, lx, ly);
                                }
                                Some(SurfaceRole::ContextBar) => {
                                    state.on_context_bar_touch_down(-100, lx, ly, conn, qh);
                                }
                                Some(
                                    SurfaceRole::SelHandleStart
                                    | SurfaceRole::SelHandleEnd
                                    | SurfaceRole::HomeBar
                                    | SurfaceRole::HomeBarHud
                                    | SurfaceRole::CursorBeacon,
                                )
                                | None => {}
                            }
                        }
                        wl_pointer::ButtonState::Released => {
                            state.pointer_left_down = false;
                            match state.pointer_surface {
                                Some(SurfaceRole::Ball) => state.on_ball_release(None, conn, qh),
                                Some(SurfaceRole::Trackpad) => {
                                    state.on_trackpad_touch_up(-100, conn, qh);
                                }
                                Some(SurfaceRole::Keyboard) => {
                                    state.on_keyboard_touch_up(-100, qh);
                                }
                                Some(SurfaceRole::NineGrid) => {
                                    state.on_nine_grid_touch_up(-100, conn, qh);
                                }
                                Some(SurfaceRole::Agent) => {
                                    state.on_agent_touch_up(-100, conn, qh);
                                }
                                Some(SurfaceRole::Settings) => {
                                    state.on_settings_touch_up(-100, None, conn, qh);
                                }
                                Some(SurfaceRole::ContextBar) => {
                                    state.on_context_bar_touch_up(-100, conn, qh);
                                }
                                _ => {}
                            }
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
}

// 无需处理子事件的基础协议对象空实现
impl Dispatch<wl_compositor::WlCompositor, ()> for AppState {
    fn event(
        _: &mut Self,
        _: &wl_compositor::WlCompositor,
        _: wl_compositor::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
impl Dispatch<wl_surface::WlSurface, SurfaceRole> for AppState {
    fn event(
        _: &mut Self,
        _: &wl_surface::WlSurface,
        _: wl_surface::Event,
        _: &SurfaceRole,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
impl Dispatch<wl_region::WlRegion, ()> for AppState {
    fn event(
        _: &mut Self,
        _: &wl_region::WlRegion,
        _: wl_region::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
impl Dispatch<wl_shm::WlShm, ()> for AppState {
    fn event(
        _: &mut Self,
        _: &wl_shm::WlShm,
        _: wl_shm::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
impl Dispatch<wl_shm_pool::WlShmPool, ()> for AppState {
    fn event(
        _: &mut Self,
        _: &wl_shm_pool::WlShmPool,
        _: wl_shm_pool::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
impl Dispatch<ZwlrLayerShellV1, ()> for AppState {
    fn event(
        _: &mut Self,
        _: &ZwlrLayerShellV1,
        _: wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_shell_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
impl Dispatch<ZwlrVirtualPointerManagerV1, ()> for AppState {
    fn event(
        _: &mut Self,
        _: &ZwlrVirtualPointerManagerV1,
        _: wayland_protocols_wlr::virtual_pointer::v1::client::zwlr_virtual_pointer_manager_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
impl Dispatch<ZwlrVirtualPointerV1, ()> for AppState {
    fn event(
        _: &mut Self,
        _: &ZwlrVirtualPointerV1,
        _: wayland_protocols_wlr::virtual_pointer::v1::client::zwlr_virtual_pointer_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
impl Dispatch<ZwpVirtualKeyboardManagerV1, ()> for AppState {
    fn event(
        _: &mut Self,
        _: &ZwpVirtualKeyboardManagerV1,
        _: wayland_protocols_misc::zwp_virtual_keyboard_v1::client::zwp_virtual_keyboard_manager_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
impl Dispatch<ZwpVirtualKeyboardV1, ()> for AppState {
    fn event(
        _: &mut Self,
        _: &ZwpVirtualKeyboardV1,
        _: wayland_protocols_misc::zwp_virtual_keyboard_v1::client::zwp_virtual_keyboard_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

} // mod wayland_dispatch

#[cfg(all(test, target_os = "macos"))]
mod macos_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snap_ball_pos_keeps_interior_free_and_snaps_only_near_edges() {
        assert_eq!(AppState::snap_ball_pos(820, 540, 68, 1696, 1200, 42), (820, 540));
        assert_eq!(AppState::snap_ball_pos(300, 260, 68, 1696, 1200, 42), (300, 260));
        assert_eq!(AppState::snap_ball_pos(38, 540, 68, 1696, 1200, 42), (6, 540));
        assert_eq!(AppState::snap_ball_pos(1595, 540, 68, 1696, 1200, 42), (1622, 540));
        assert_eq!(AppState::snap_ball_pos(820, 60, 68, 1696, 1200, 42), (820, 34));
        assert_eq!(AppState::snap_ball_pos(820, 1100, 68, 1696, 1200, 42), (820, 1126));
    }

    fn rects_overlap(a: (i32, i32, u32, u32), b: (i32, i32, u32, u32)) -> bool {
        let a_right = a.0 + a.2 as i32;
        let a_bottom = a.1 + a.3 as i32;
        let b_right = b.0 + b.2 as i32;
        let b_bottom = b.1 + b.3 as i32;
        a.0 < b_right && a_right > b.0 && a.1 < b_bottom && a_bottom > b.1
    }

    #[test]
    fn keyboard_fits_around_a_centered_trackpad_on_a_small_screen() {
        let mut app = AppState::new(AppConfig::default(), false, Default::default());
        app.screen_w = 1280;
        app.screen_h = 800;
        let pad = (452, 254, 376, 292);
        let preferred = PanelPlacement {
            x: 200,
            y: 240,
            scale: 1.0,
        };
        let p = app.place_deck_around_trackpad(ModeId::Keyboard, preferred, pad);
        let (_, w, h) = app.measure_panel_size(ModeId::Keyboard, p.scale);
        assert!((KB_MIN_SCALE..preferred.scale).contains(&p.scale));
        assert!(!rects_overlap(pad, (p.x, p.y, w, h)));
        assert!(p.x >= 6 && p.y >= 6);
        assert!(p.x + w as i32 <= app.screen_w as i32 - 6);
        assert!(p.y + h as i32 <= app.screen_h as i32 - 6);
    }

    #[test]
    fn auto_tiled_multi_panel_layouts_never_overlap_and_fit_screen_bounds() {
        let combos: &[&[ModeId]] = &[
            &[ModeId::Agent, ModeId::NineGrid],
            &[ModeId::Mouse, ModeId::NineGrid],
            &[ModeId::NineGrid, ModeId::Keyboard],
            &[ModeId::Agent, ModeId::Keyboard],
            &[ModeId::Mouse, ModeId::Keyboard],
            &[ModeId::Mouse, ModeId::Agent],
            &[ModeId::Mouse, ModeId::Agent, ModeId::NineGrid],
            &[ModeId::Mouse, ModeId::Agent, ModeId::Keyboard],
        ];
        let resolutions = [
            (1920u32, 1080u32),
            (1696, 1200),
            (1440, 900),
            (1280, 800),
            (900, 1400),
        ];

        let mut app = AppState::new(
            AppConfig::default(),
            false,
            std::path::PathBuf::from("/tmp/gesturegear-test-config.toml"),
        );
        app.persist = PersistentState::default();

        for (sw, sh) in resolutions {
            app.screen_w = sw;
            app.screen_h = sh;

            for &combo in combos {
                let geom = app.compute_default_layout_geometry(combo);
                let mut rects: Vec<(ModeId, (i32, i32, u32, u32))> = Vec::new();
                for &m in combo {
                    let p = geom
                        .get(m)
                        .unwrap_or_else(|| panic!("missing placement for {:?} at {}x{}", m, sw, sh));
                    let (_s, w, h) = app.measure_panel_size(m, p.scale);
                    assert!(
                        p.x >= 6 && p.y >= 6,
                        "panel {:?} out of top/left bound at {}x{}: ({}, {})",
                        m,
                        sw,
                        sh,
                        p.x,
                        p.y
                    );
                    assert!(
                        p.x + w as i32 <= sw as i32 - 6 && p.y + h as i32 <= sh as i32 - 6,
                        "panel {:?} exceeds bottom/right bound at {}x{}: rect=({}, {}, {}, {})",
                        m,
                        sw,
                        sh,
                        p.x,
                        p.y,
                        w,
                        h
                    );
                    rects.push((m, (p.x, p.y, w, h)));
                }

                for i in 0..rects.len() {
                    for j in (i + 1)..rects.len() {
                        assert!(
                            !rects_overlap(rects[i].1, rects[j].1),
                            "panels {:?} {:?} and {:?} {:?} overlap at {}x{} in combo {:?}",
                            rects[i].0,
                            rects[i].1,
                            rects[j].0,
                            rects[j].1,
                            sw,
                            sh,
                            combo
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn layout_picker_and_legacy_state_migration_preserve_independent_geometries() {
        let mut state = PersistentState {
            agent_x: Some(120),
            agent_y: Some(240),
            agent_scale: Some(1.15),
            keyboard_x: Some(420),
            keyboard_y: Some(680),
            keyboard_scale: Some(0.95),
            last_mode: Some(ModeId::Agent),
            ..PersistentState::default()
        };
        state.migrate_legacy();

        assert_eq!(state.last_layout.as_deref(), Some("agent"));
        assert_eq!(state.last_panels, vec![ModeId::Agent]);
        assert_eq!(
            state.layouts.get("agent").and_then(|g| g.agent),
            Some(PanelPlacement {
                x: 120,
                y: 240,
                scale: 1.15,
            })
        );

        // 为组合布局 "agent+keyboard" 保存独立几何后，不影响单面板 "agent" 的独立坐标记忆
        let mut duo = SavedLayoutGeometry::default();
        duo.set(
            ModeId::Agent,
            PanelPlacement {
                x: 24,
                y: 800,
                scale: 0.92,
            },
        );
        duo.set(
            ModeId::Keyboard,
            PanelPlacement {
                x: 560,
                y: 802,
                scale: 0.92,
            },
        );
        state.layouts.insert("agent+keyboard".into(), duo);
        state.last_layout = Some("agent+keyboard".into());
        state.last_panels = vec![ModeId::Agent, ModeId::Keyboard];

        assert_eq!(
            state.layouts.get("agent").and_then(|g| g.agent).map(|p| p.x),
            Some(120)
        );
        assert_eq!(
            state
                .layouts
                .get("agent+keyboard")
                .and_then(|g| g.agent)
                .map(|p| p.x),
            Some(24)
        );

        let mut app = AppState::new(
            AppConfig::default(),
            false,
            std::path::PathBuf::from("/tmp/gesturegear-test-config2.toml"),
        );
        app.persist = state;
        assert_eq!(
            app.resolve_saved_last_layout(),
            Some((
                "agent+keyboard".into(),
                vec![ModeId::Agent, ModeId::Keyboard]
            ))
        );
        let picker = app.build_layout_picker_items();
        assert_eq!(picker.len(), 10);
        assert!(picker.iter().any(|i| i.action == "layout:nine_grid"));
        assert!(picker.iter().any(|i| i.action == "layout:agent+nine_grid"));
        assert!(picker.iter().any(|i| i.action == "layout:agent+keyboard"));
        assert!(picker
            .iter()
            .any(|i| i.action == "layout:mouse+agent+keyboard"));

        // 收起面板后应持久化 panels_open = Some(false)，避免重启时误弹已关闭的键盘，同时保留单击浮球记忆的 last_layout
        app.persist.panels_open = Some(true);
        app.collapse_all_panels();
        assert_eq!(app.persist.panels_open, Some(false));
        assert_eq!(app.persist.last_layout.as_deref(), Some("agent+keyboard"));
    }

    #[test]
    fn transient_ax_busy_timeout_preserves_open_context_ring_and_settles_after_retry_limit() {
        let mut app = AppState::new(
            AppConfig::default(),
            false,
            std::path::PathBuf::from("/tmp/gesturegear-test-ax-timeout.toml"),
        );

        let healthy_input_snap = ContextSnapshot {
            front_pid: 888,
            window_hash: 0x55AA,
            click_seq: 1,
            ax_trusted: true,
            bundle_id: "com.electron.app".into(),
            app_name: "ElectronApp".into(),
            has_window: true,
            is_editable_input: true,
            display_count: 1,
            ..ContextSnapshot::default()
        };
        assert!(app.ingest_context_snapshot(healthy_input_snap.clone()));
        assert_eq!(
            app.context_engine.ring.as_ref().map(|r| r.tag.as_str()),
            Some("输入")
        );
        assert_eq!(app.ax_busy_consecutive_timeouts, 0);

        // 模拟同机 Electron 渲染进程流式高负载输出导致 AX 60ms 超时（返回残缺快照 is_editable_input = false）
        let transient_busy_snap = ContextSnapshot {
            front_pid: 888,
            window_hash: 0x55AA,
            click_seq: 1,
            ax_trusted: true,
            bundle_id: "com.electron.app".into(),
            app_name: "ElectronApp".into(),
            has_window: true,
            is_editable_input: false,
            ax_busy_timeout: true,
            display_count: 1,
            ..ContextSnapshot::default()
        };
        assert!(!app.ingest_context_snapshot(transient_busy_snap.clone()));
        assert_eq!(
            app.context_engine.ring.as_ref().map(|r| r.tag.as_str()),
            Some("输入"),
            "transient AX busy timeout on same front_pid must not tear down active input ring"
        );
        assert_eq!(app.ax_busy_consecutive_timeouts, 1);
        assert!(app.pending_context_refresh_at.is_some());

        // 恢复正常快照后重试计数清零，保持稳态圆环
        app.pending_context_refresh_at = None;
        assert!(app.ingest_context_snapshot(healthy_input_snap));
        assert_eq!(app.ax_busy_consecutive_timeouts, 0);
        assert_eq!(
            app.context_engine.ring.as_ref().map(|r| r.tag.as_str()),
            Some("输入")
        );

        // 连续 3 次超时均保持稳态，第 4 次自动放行收敛以避免异常 AX 应用无限重试
        assert!(!app.ingest_context_snapshot(transient_busy_snap.clone()));
        assert!(!app.ingest_context_snapshot(transient_busy_snap.clone()));
        assert!(!app.ingest_context_snapshot(transient_busy_snap.clone()));
        assert_eq!(app.ax_busy_consecutive_timeouts, 3);
        assert!(app.ingest_context_snapshot(transient_busy_snap));
        assert_eq!(app.ax_busy_consecutive_timeouts, 0);
        assert!(app.context_engine.ring.is_none());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_context_ring_center_long_press_defers_window_destroy_and_preserves_radial_slide_selection() {
        use crate::macos::{
            GgMacRawEvent, PlatformConn, PlatformQh, GG_EV_MOUSE_DOWN, GG_EV_MOUSE_DRAGGED,
            GG_EV_MOUSE_UP,
        };

        fn dummy_mac_window(role: SurfaceRole, win_id: u64, x: i32, y: i32, w: u32, h: u32) -> LayerWindow {
            LayerWindow {
                role,
                win_id,
                handle: ptr::null_mut(),
                logical_w: w,
                logical_h: h,
                pos: SyncedPos::new(x, y),
                configured: true,
                configure_inflight: false,
                needs_redraw: false,
                force_position_sync: false,
                transparency_percent: 0,
                pixmap: None,
            }
        }

        let mut app = AppState::new(
            AppConfig::default(),
            false,
            std::path::PathBuf::from("/tmp/gesturegear-test-macos-radial.toml"),
        );
        app.screen_w = 1440;
        app.screen_h = 900;
        let conn = PlatformConn;
        let qh = PlatformQh::new();

        let bsize = app.ball_surface_size();
        let bx = 600i32;
        let by = 400i32;
        app.ball_win = Some(dummy_mac_window(SurfaceRole::Ball, 1, bx, by, bsize, bsize));

        // 1. 验证 sync_context_ui 在浮球视觉状态未变化时不重复置位 needs_redraw
        app.sync_context_ui(&qh);
        assert_eq!(app.ball_win.as_ref().map(|w| w.needs_redraw), Some(true));
        if let Some(bw) = &mut app.ball_win {
            bw.needs_redraw = false;
        }
        app.sync_context_ui(&qh);
        assert_eq!(app.ball_win.as_ref().map(|w| w.needs_redraw), Some(false));

        // 2. 模拟悬浮球外圈展开 ContextBar 时，从中心圆盘按下长按并滑选轮盘扇区
        let model = app.context_engine.build_unified_global_ring_model(
            &app.config.smart_context,
            &app.config.radial.items,
            false,
        );
        let cb_layout = ContextRingLayout::compute(
            &model,
            app.config.smart_context.scale,
            app.screen_w,
            app.screen_h,
            (bx, by, bsize),
            "ball",
        );
        app.quick_ring_open = true;
        app.context_bar_state = Some(ContextBarState {
            window: dummy_mac_window(
                SurfaceRole::ContextBar,
                2,
                cb_layout.radial.surf_x,
                cb_layout.radial.surf_y,
                cb_layout.radial.surf_w,
                cb_layout.radial.surf_h,
            ),
            layout: ContextOverlayLayout::Ring(cb_layout),
            model,
            touches: HashMap::new(),
            hovered_idx: None,
            pressed_idx: None,
            flash: None,
            voice_touch_id: None,
        });

        let center_gx = bx as f64 + bsize as f64 * 0.5;
        let center_gy = by as f64 + bsize as f64 * 0.5;

        // 按下 ContextBar 中心圆盘
        app.handle_macos_event(
            GgMacRawEvent {
                kind: GG_EV_MOUSE_DOWN,
                role: SurfaceRole::ContextBar as u32,
                win_id: 2,
                global_x: center_gx,
                global_y: center_gy,
                local_x: 0.0,
                local_y: 0.0,
                delta_x: 0.0,
                delta_y: 0.0,
                width: 0,
                height: 0,
                scale: 2,
                touch_id: 0,
                flags: 0,
            },
            &conn,
            &qh,
        );
        assert!(matches!(app.ball_gesture, BallGesture::Pressed { .. }));
        assert!(app.mac_pointer_grab.is_some());

        // 按住交互期间若收到外部 GG_EV_CONTEXT_CHANGED，必须挂起延后刷新而非打断当前按压手势
        app.pending_context_refresh_at = None;
        app.refresh_platform_context(&qh);
        assert!(
            app.pending_context_refresh_at.is_some(),
            "context refresh during active pointer grab must defer instead of polling synchronously"
        );
        assert!(app.context_bar_state.is_some());

        // 模拟长按 320ms 到期展开轮盘：ContextBar 窗口必须暂存延迟销毁而非按住中途直接 drop
        app.quick_ring_open = false;
        app.dismiss_context_bar();
        assert!(app.context_bar_state.is_none());
        assert_eq!(app.mac_deferred_destroy_windows.len(), 1);

        let items = vec![
            RadialItemConfig {
                label: "统一设置".into(),
                action: "layout:collapse".into(),
            },
            RadialItemConfig {
                label: "收起".into(),
                action: "layout:collapse".into(),
            },
        ];
        let rlayout = RadialLayout::compute(
            center_gx as f32,
            center_gy as f32,
            app.screen_w,
            app.screen_h,
            app.config.radial.inner_radius,
            app.config.radial.outer_radius,
            items.len(),
        );
        let (a0, a1) = rlayout.sector_angles(0);
        let mid_a = (a0 + a1) * 0.5;
        let slide_r = (app.config.radial.inner_radius + app.config.radial.outer_radius) * 0.5;
        let slide_gx = center_gx + (slide_r * mid_a.cos()) as f64;
        let slide_gy = center_gy + (slide_r * mid_a.sin()) as f64;

        app.ball_gesture = BallGesture::RadialHold {
            touch_id: None,
            origin_win_x: bx,
            origin_win_y: by,
        };
        app.radial_state = Some(RadialMenuState {
            window: dummy_mac_window(
                SurfaceRole::Radial,
                3,
                rlayout.surf_x,
                rlayout.surf_y,
                rlayout.surf_w,
                rlayout.surf_h,
            ),
            layout: rlayout,
            items,
            active_sector: None,
            checked_sector: None,
            sticky: false,
        });

        // 继续按住外滑到第 0 个扇区 -> 正常高亮选中
        app.handle_macos_event(
            GgMacRawEvent {
                kind: GG_EV_MOUSE_DRAGGED,
                role: SurfaceRole::ContextBar as u32,
                win_id: 2,
                global_x: slide_gx,
                global_y: slide_gy,
                local_x: 0.0,
                local_y: 0.0,
                delta_x: slide_gx - center_gx,
                delta_y: slide_gy - center_gy,
                width: 0,
                height: 0,
                scale: 2,
                touch_id: 0,
                flags: 0,
            },
            &conn,
            &qh,
        );
        assert_eq!(
            app.radial_state.as_ref().and_then(|r| r.active_sector),
            Some(0)
        );

        // 松手 -> 触发扇区动作关闭轮盘，并清理暂存的旧 ContextBar 窗口
        app.handle_macos_event(
            GgMacRawEvent {
                kind: GG_EV_MOUSE_UP,
                role: SurfaceRole::ContextBar as u32,
                win_id: 2,
                global_x: slide_gx,
                global_y: slide_gy,
                local_x: 0.0,
                local_y: 0.0,
                delta_x: 0.0,
                delta_y: 0.0,
                width: 0,
                height: 0,
                scale: 2,
                touch_id: 0,
                flags: 0,
            },
            &conn,
            &qh,
        );
        assert!(app.radial_state.is_none());
        assert!(matches!(app.ball_gesture, BallGesture::Idle));
        assert!(app.mac_deferred_destroy_windows.is_empty());
    }

    #[test]
    fn context_trigger_modes_calm_pill_and_auto_and_agent_inline_card_map_work() {
        let cfg = AppConfig::default();
        assert_eq!(cfg.smart_context.normalized_trigger_mode(), "calm");

        let mut app = AppState::new(
            cfg,
            false,
            std::path::PathBuf::from("/tmp/gesturegear-test-trigger-modes.toml"),
        );

        // 1. 验证 Agent 所见即所得点选卡片到 (ZoneSel, local_idx) 的精确映射
        let left_len = app.config.agent.profiles[0].left_zone.items.len();
        assert_eq!(
            app.map_flat_agent_card_to_zone(0, 0),
            Some((ZoneSel::Left, 0))
        );
        assert_eq!(
            app.map_flat_agent_card_to_zone(0, left_len),
            Some((ZoneSel::Main(0), 0))
        );

        // 2. 感知到输入框焦点时：
        // - "calm"（静默微标球）：仅更新浮球中心图标与语义光圈，被动态下不自动弹大圆环；主动点球则展开情境环
        let input_snap = ContextSnapshot {
            front_pid: 901,
            window_hash: 0x1234,
            click_seq: 2,
            ax_trusted: true,
            bundle_id: "com.apple.Notes".into(),
            app_name: "Notes".into(),
            has_window: true,
            is_editable_input: true,
            display_count: 1,
            ..ContextSnapshot::default()
        };
        assert!(app.ingest_context_snapshot(input_snap));
        assert_eq!(app.context_engine.orb_visual.center_icon, Some('⌨'));
        assert!(
            app.resolve_active_context_overlay().is_none(),
            "calm trigger_mode should keep context ring collapsed until tapped"
        );
        app.quick_ring_open = true;
        let (tapped_model, tapped_pos, use_pill) = app
            .resolve_active_context_overlay()
            .expect("tapping ball in calm mode should expand sensed ring");
        assert_eq!(tapped_model.tag, "输入");
        assert_eq!(tapped_pos, "ball");
        assert!(!use_pill);
        app.quick_ring_open = false;

        // 3. 切换为 "pill"（PopClip 轻量横向胶囊条）：被动态自动浮现胶囊条 (use_pill = true)
        app.config.smart_context.trigger_mode = "pill".into();
        let (pill_model, _, use_pill_bar) = app
            .resolve_active_context_overlay()
            .expect("pill trigger_mode should auto-present horizontal capsule bar");
        assert_eq!(pill_model.tag, "输入");
        assert!(use_pill_bar);

        // 4. 切换为 "auto"（自动弹圆环）：被动态自动展开毛玻璃情境圆环 (use_pill = false)
        app.config.smart_context.trigger_mode = "auto".into();
        let (auto_model, _, auto_use_pill) = app
            .resolve_active_context_overlay()
            .expect("auto trigger_mode should auto-present context ring");
        assert_eq!(auto_model.tag, "输入");
        assert!(!auto_use_pill);

        // 5. 在 "calm" 模式下，4 秒撤销删除安全护盾仍必须立即自动弹出，保障零误删
        app.config.smart_context.trigger_mode = "calm".into();
        app.context_engine
            .arm_undo_delete_shield(Duration::from_millis(4000));
        let finder_snap = ContextSnapshot {
            front_pid: 902,
            window_hash: 0x5678,
            click_seq: 3,
            ax_trusted: true,
            is_finder: true,
            bundle_id: "com.apple.finder".into(),
            app_name: "Finder".into(),
            has_window: true,
            display_count: 1,
            ..ContextSnapshot::default()
        };
        assert!(app.ingest_context_snapshot(finder_snap));
        assert!(app.context_engine.immediate_shield);
        let (shield_model, _, shield_pill) = app
            .resolve_active_context_overlay()
            .expect("immediate undo shield must surface even in calm mode");
        assert!(!shield_pill);
        assert_eq!(shield_model.tint, ContextThemeTint::UndoShield);

        // 6. 旧版 config.toml 缺省 trigger_mode 与 preset 字段时保持无损反序列化兼容
        let legacy: AppConfig = toml::from_str(
            r##"
            ball_diameter = 54
            [theme]
            bg_hex = "#112233"
            fg_hex = "#eeeeee"
            accent_hex = "#ff8800"
            panel_alpha = 0.88
            [smart_context]
            enabled = true
            position_mode = "cursor"
            "##,
        )
        .expect("legacy config without trigger_mode or theme.preset must deserialize cleanly");
        assert_eq!(legacy.smart_context.normalized_trigger_mode(), "calm");
        assert_eq!(legacy.theme.preset, "auto");
    }

    #[test]
    fn secure_input_clears_t9_buffer_stops_voice_recording_and_classifies_blocked_actions() {
        let mut app = AppState::new(
            AppConfig::default(),
            false,
            std::path::PathBuf::from("/tmp/gesturegear-test-secure-cross.toml"),
        );

        // 1. 验证动作级安全拦截策略（覆盖 Agent submit:/draft:/text:、语音及复合 seq:）
        for blocked in [
            "voice",
            "VOICE_INPUT",
            "submit:git push --force",
            "draft:sudo password leak",
            "text:hello world",
            "seq:key:TAB;submit:secret",
            "seq:draft:prompt;key:ENTER",
            "seq:voice",
        ] {
            assert!(
                is_action_blocked_in_secure_input(blocked),
                "{blocked} must be blocked in secure input"
            );
        }
        for allowed in [
            "paste",
            "select_all",
            "clear_input",
            "key:ENTER",
            "key:CTRL+C",
            "key:ESC",
            "seq:select_all;key:BACKSPACE",
        ] {
            assert!(
                !is_action_blocked_in_secure_input(allowed),
                "{allowed} should remain allowed in secure input"
            );
        }

        // 2. 进入外部安全态前若存在 T9 未上屏拼音缓冲与语音录音态，进入瞬间立即清空且不写词库
        let t0 = Instant::now();
        app.ensure_t9_engine().on_digit_key(6, t0);
        app.ensure_t9_engine().on_digit_key(4, t0);
        assert!(app.ensure_t9_engine().is_composing());
        app.voice_tap_recording = true;
        app.context_engine.voice_recording_active = true;

        let secure_snap = ContextSnapshot {
            front_pid: 930,
            window_hash: 0xABCD,
            click_seq: 1,
            ax_trusted: true,
            bundle_id: "com.apple.Terminal".into(),
            app_name: "Terminal".into(),
            has_window: true,
            is_terminal: true,
            is_secure_input: true,
            display_count: 1,
            ..ContextSnapshot::default()
        };
        assert!(app.ingest_context_snapshot(secure_snap));
        assert!(app.secure_input_active);
        assert!(app.is_external_secure_input());
        assert!(!app.voice_tap_recording);
        assert!(!app.context_engine.voice_recording_active);
        assert!(!app.ensure_t9_engine().is_composing());
        assert!(app.ensure_t9_engine().suppress_user_dict_learning);
        assert!(app.input_engine.test_committed_texts.is_empty());
        assert_eq!(app.context_engine.orb_visual.center_icon, Some('🔒'));
        assert_eq!(
            app.context_engine.orb_visual.tint,
            Some(ContextThemeTint::UndoShield)
        );
        let _ = app.input_engine.is_holding_chord();
    }
}
