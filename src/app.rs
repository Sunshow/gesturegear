use std::collections::HashMap;
#[cfg(target_os = "linux")]
use std::os::fd::BorrowedFd;
use std::ptr;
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
type RenderShm = wl_shm::WlShm;
#[cfg(target_os = "macos")]
type RenderShm = ();

use crate::action::{execute_action, press_voice_key, release_voice_key};
use crate::agent_pad::{AgentHit, AgentPadLayout, ScrollStripMode};
use crate::config::{AppConfig, PersistentState, RadialItemConfig, ResolvedPalette};
use crate::config_ui::{
    apply_config_hit, ConfigHit, ConfigUiLayout, ConfigUiState, TextOp, SAVED_FLASH,
};
use crate::input::{
    hypr_ensure_noanim_layer_rule, VirtualInputEngine, BTN_LEFT, BTN_RIGHT, KEY_BACKSPACE,
    KEY_DOWN, KEY_ENTER, KEY_PAGEDOWN, KEY_PAGEUP, KEY_SPACE, KEY_TAB, KEY_UP,
};
use crate::keyboard::{KeyKind, KeyboardHit, KeyboardLayout, ModifierBank, KEYS_87};
use crate::modes::{ModeCycle, ModeId};
#[cfg(target_os = "linux")]
use crate::render::copy_pixmap_to_argb8888;
use crate::render::{
    draw_agent_config, draw_agent_pad, draw_ball, draw_keyboard, draw_radial_menu, draw_settings,
    draw_trackpad, FontRenderer, RadialHit, RadialLayout, SettingsHit, SettingsUiLayout,
    TrackpadHit, TrackpadZones,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceRole {
    Ball = 0,
    Radial = 1,
    Trackpad = 2,
    Keyboard = 3,
    Agent = 4,
    Settings = 5,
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
        copy_pixmap_to_argb8888(pixmap, slot.slice_mut());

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
    pixmap: Option<Pixmap>,
}

#[cfg(target_os = "macos")]
impl LayerWindow {
    pub fn create_macos(
        role: SurfaceRole,
        _namespace: &str,
        x: i32,
        y: i32,
        w: u32,
        h: u32,
    ) -> Self {
        let win_id = crate::macos::next_window_id();
        let handle = unsafe {
            crate::macos::gg_macos_window_create(role as u32, win_id, x, y, w.max(1), h.max(1))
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
        if self.pos.active_x == self.pos.target_x && self.pos.active_y == self.pos.target_y {
            return;
        }
        self.pos.active_x = self.pos.target_x;
        self.pos.active_y = self.pos.target_y;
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

    pub fn set_empty_input_region_macos(&self) {
        if !self.handle.is_null() {
            unsafe {
                crate::macos::gg_macos_window_set_ignores_mouse(self.handle, true);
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
    double_tap_dragging: bool,
    btn_left_finger_held: bool,
    right_flash_until: Option<Instant>,
    touch_indicator: Option<(f32, f32)>,
}

#[derive(Debug, Clone)]
struct KeyboardTouchPoint {
    hit: KeyboardHit,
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
    touches: HashMap<i32, SettingsTouchPoint>,
    header_grab: Option<(i32, i32, f64, f64)>,
}

pub struct AppState {
    pub running: bool,
    pub config: AppConfig,
    pub palette: ResolvedPalette,
    pub persist: PersistentState,
    pub modes: ModeCycle,
    pub font: FontRenderer,
    pub input_engine: VirtualInputEngine,
    /// 当前实际加载的配置文件路径（配置界面修改后写回该文件）
    pub config_path: std::path::PathBuf,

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

    // 窗口与手势状态
    pub ball_win: Option<LayerWindow>,
    ball_gesture: BallGesture,
    radial_state: Option<RadialMenuState>,
    trackpad_state: Option<TrackpadState>,
    keyboard_state: Option<KeyboardState>,
    agent_state: Option<AgentPadState>,
    settings_state: Option<SettingsState>,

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

        Self {
            running: true,
            config,
            palette,
            persist,
            modes,
            font,
            input_engine: VirtualInputEngine::new(),
            config_path,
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
            ball_win: None,
            ball_gesture: BallGesture::Idle,
            radial_state: None,
            trackpad_state: None,
            keyboard_state: None,
            agent_state: None,
            settings_state: None,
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
        #[cfg(target_os = "linux")]
        {
            let (Some(compositor), Some(layer_shell)) = (&self.compositor, &self.layer_shell)
            else {
                return None;
            };
            Some(LayerWindow::create(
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
            ))
        }
        #[cfg(target_os = "macos")]
        {
            let _ = qh;
            Some(LayerWindow::create_macos(role, namespace, x, y, w, h))
        }
    }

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

        // 记住上次打开的面板形态：启动时直接恢复，省去多次点击
        if self.config.restore_last_mode {
            if let Some(last) = self.persist.last_mode {
                if last != ModeId::Ball && self.modes.contains(last) {
                    self.switch_to_mode(last, qh);
                }
            }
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
        }
    }

    /// 计算事件循环下一次需要唤醒的超时毫秒数（空闲时返回 -1 完全零唤醒休眠）
    pub fn next_timeout_ms(&self) -> i32 {
        let now = Instant::now();
        let mut min_wait: Option<Duration> = None;

        // 1. 长按定时器
        if let BallGesture::Pressed { down_at, .. } = &self.ball_gesture {
            let target = *down_at + Duration::from_millis(self.config.long_press_ms);
            let rem = target.saturating_duration_since(now);
            min_wait = Some(min_wait.map_or(rem, |m| m.min(rem)));
        }

        // 2. 虚拟触控板右键高亮恢复定时器
        if let Some(tp) = &self.trackpad_state {
            if let Some(until) = tp.right_flash_until {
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

        // 5. 悬浮球闲置半透明定时器（仅在收起态且未打开轮盘时变淡）
        if !self.is_idle_dimmed
            && self.modes.current() == ModeId::Ball
            && self.radial_state.is_none()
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

    /// 处理定时器到期与按需重绘
    pub fn tick_timers_and_render(&mut self, conn: &Connection, qh: &QueueHandle<Self>) {
        let now = Instant::now();

        // 1. 检查悬浮球长按展开环形轮盘菜单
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
            self.ball_gesture = BallGesture::RadialHold {
                touch_id: tid,
                origin_win_x: ox,
                origin_win_y: oy,
            };
            self.open_radial_menu(qh, false);
        }

        // 2. 检查虚拟触控板右键闪烁复位
        if let Some(tp) = &mut self.trackpad_state {
            if let Some(until) = tp.right_flash_until {
                if now >= until {
                    tp.right_flash_until = None;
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
            let voice_key = self.config.agent.voice_key.clone();
            execute_action(&act, &mut self.input_engine, conn, &voice_key);
        }

        // 5. 检查悬浮球闲置半透明
        if !self.is_idle_dimmed
            && self.modes.current() == ModeId::Ball
            && self.radial_state.is_none()
            && matches!(self.ball_gesture, BallGesture::Idle)
            && now.duration_since(self.last_activity)
                >= Duration::from_millis(self.config.idle_timeout_ms)
        {
            self.is_idle_dimmed = true;
            if let Some(bw) = &mut self.ball_win {
                bw.needs_redraw = true;
            }
        }

        if let Some(bw) = &mut self.ball_win {
            bw.commit_pending_move();
        }
        if let Some(tp) = &mut self.trackpad_state {
            tp.window.commit_pending_move();
        }
        if let Some(kb) = &mut self.keyboard_state {
            kb.window.commit_pending_move();
        }
        if let Some(ag) = &mut self.agent_state {
            ag.window.commit_pending_move();
        }
        if let Some(st) = &mut self.settings_state {
            st.window.commit_pending_move();
        }
        self.render_dirty_surfaces(qh);
        let _ = conn.flush();
    }

    pub fn render_dirty_surfaces(&mut self, qh: &QueueHandle<Self>) {
        #[cfg(target_os = "linux")]
        let Some(shm) = self.shm.clone() else {
            return;
        };
        #[cfg(target_os = "macos")]
        let shm: RenderShm = ();
        let scale = self.output_scale.max(1);
        let switch_kb_is_agent = self.resolve_default_keyboard_mode() == Some(ModeId::Agent);

        if let Some(bw) = &mut self.ball_win {
            if bw.needs_redraw && bw.configured {
                let pressed = !matches!(self.ball_gesture, BallGesture::Idle)
                    || self.radial_state.is_some();
                let opacity = if self.is_idle_dimmed && !pressed {
                    self.config.idle_opacity.clamp(0.15, 1.0)
                } else {
                    1.0
                };
                let diameter = self.config.ball_diameter as f32;
                let mode = self.modes.current();
                let status_active = match mode {
                    ModeId::Mouse => self.input_engine.drag_locked,
                    ModeId::Keyboard => self
                        .keyboard_state
                        .as_ref()
                        .map(|kb| kb.modifiers.has_any_active())
                        .unwrap_or(false),
                    ModeId::Ball | ModeId::Agent => false,
                };
                let palette = self.palette;
                let font = &self.font;
                bw.render_with(&shm, qh, scale, |pixmap, s| {
                    draw_ball(
                        pixmap,
                        s,
                        diameter,
                        mode,
                        pressed,
                        status_active,
                        opacity,
                        &palette,
                        font,
                    );
                });
            }
        }

        if let Some(rs) = &mut self.radial_state {
            if rs.window.needs_redraw && rs.window.configured {
                let layout = rs.layout.clone();
                let items = rs.items.clone();
                let active = rs.active_sector;
                let sticky = rs.sticky;
                let palette = self.palette;
                let font = &self.font;
                rs.window.render_with(&shm, qh, scale, |pixmap, s| {
                    draw_radial_menu(pixmap, s, &layout, &items, active, sticky, &palette, font);
                });
            }
        }

        if let Some(tp) = &mut self.trackpad_state {
            if tp.window.needs_redraw && tp.window.configured {
                let zones = tp.zones;
                let left_held = self.input_engine.left_pressed;
                let drag_locked = self.input_engine.drag_locked;
                let right_flash = tp.right_flash_until.is_some();
                let indicator = tp.touch_indicator;
                let resizing = tp.resize_grab.is_some();
                let palette = self.palette;
                let font = &self.font;
                tp.window.render_with(&shm, qh, scale, |pixmap, s| {
                    draw_trackpad(
                        pixmap,
                        s,
                        &zones,
                        left_held,
                        drag_locked,
                        right_flash,
                        indicator,
                        resizing,
                        switch_kb_is_agent,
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
                let voice_flash = ag.voice_flash.is_some() || ag.voice_touch_id.is_some();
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
                    ag.window.render_with(&shm, qh, scale, |pixmap, s| {
                        draw_agent_pad(
                            pixmap,
                            s,
                            &layout,
                            &pressed_cards,
                            flashing,
                            voice_flash,
                            scroll_ind,
                            resizing,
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
                let default_keyboard = self.config.default_keyboard.clone();
                let restore_last = self.config.restore_last_mode;
                let tap_mode = self.config.ball_tap_mode.clone();
                let palette = self.palette;
                let font = &self.font;
                st.window.render_with(&shm, qh, scale, |pixmap, s| {
                    draw_settings(
                        pixmap,
                        s,
                        &layout,
                        &default_keyboard,
                        restore_last,
                        &tap_mode,
                        &palette,
                        font,
                    );
                });
            }
        }
    }

    fn open_radial_menu(&mut self, qh: &QueueHandle<Self>, sticky: bool) {
        let items = self.config.radial.items.clone();
        self.open_radial_menu_with_items(qh, sticky, items);
    }

    fn open_radial_menu_with_items(
        &mut self,
        qh: &QueueHandle<Self>,
        sticky: bool,
        items: Vec<RadialItemConfig>,
    ) {
        if items.is_empty() {
            self.close_radial_menu();
            return;
        }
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
            self.config.radial.outer_radius,
            items.len(),
        );

        let Some(win) = self.create_overlay_window(
            SurfaceRole::Radial,
            "gesturegear-radial",
            qh,
            layout.surf_x,
            layout.surf_y,
            layout.surf_w,
            layout.surf_h,
        ) else {
            return;
        };
        if !sticky {
            // 长按按住滑动期间，触点抓取在 ball_surface 上，轮盘本身保持点击穿透即可
            self.set_window_empty_input(&win, qh);
        }

        self.radial_state = Some(RadialMenuState {
            window: win,
            layout,
            items,
            active_sector: None,
            sticky,
        });
        if let Some(bw_mut) = &mut self.ball_win {
            bw_mut.needs_redraw = true;
        }
    }

    /// 构建二级「工作模式」选择菜单：优先使用 radial.mode_items 自定义配置，
    /// 留空则自动列出 modes 中已启用的所有非悬浮球形态。
    fn build_mode_picker_items(&self) -> Vec<RadialItemConfig> {
        let mut items = Vec::new();
        for item in &self.config.radial.mode_items {
            let Some(mode) = Self::parse_mode_action(&item.action) else {
                continue;
            };
            if mode != ModeId::Ball && self.modes.contains(mode) {
                items.push(item.clone());
            }
        }
        if items.is_empty() {
            for &mode in self.modes.enabled_modes() {
                if mode == ModeId::Ball {
                    continue;
                }
                items.push(RadialItemConfig {
                    label: mode.radial_label().into(),
                    action: format!("mode:{}", mode.config_key()),
                });
            }
        }
        items
    }

    fn open_mode_picker(&mut self, qh: &QueueHandle<Self>) {
        let items = self.build_mode_picker_items();
        self.open_radial_menu_with_items(qh, true, items);
    }

    fn parse_mode_action(action: &str) -> Option<ModeId> {
        action
            .trim()
            .strip_prefix("mode:")
            .and_then(ModeId::from_config_key)
    }

    fn is_mode_picker_action(action: &str) -> bool {
        matches!(
            action.trim().to_ascii_lowercase().as_str(),
            "modes" | "switch_mode" | "mode_menu" | "mode_picker"
        )
    }

    fn dispatch_radial_action(
        &mut self,
        action: &str,
        conn: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        let act = action.trim();
        if Self::is_mode_picker_action(act) {
            self.open_mode_picker(qh);
            return;
        }
        if let Some(target) = Self::parse_mode_action(act) {
            if target == ModeId::Ball || self.modes.contains(target) {
                self.switch_to_mode(target, qh);
            } else {
                eprintln!(
                    "[gesturegear] 模式 {} 未在 modes 中启用，已忽略",
                    target.config_key()
                );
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
        let voice_key = self.config.agent.voice_key.clone();
        execute_action(act, &mut self.input_engine, conn, &voice_key);
    }

    fn close_radial_menu(&mut self) {
        if self.radial_state.take().is_some() {
            if let Some(bw) = &mut self.ball_win {
                bw.needs_redraw = true;
            }
        }
    }

    fn apply_mode_transition(&mut self, prev: ModeId, next: ModeId, qh: &QueueHandle<Self>) {
        if prev == next {
            return;
        }
        // 记忆最近打开的非悬浮球形态（写入 state.toml，重启后自动恢复）
        if next != ModeId::Ball && self.persist.last_mode != Some(next) {
            self.persist.last_mode = Some(next);
            self.persist.save();
        }
        match prev {
            ModeId::Mouse => {
                self.trackpad_state = None;
                self.input_engine.on_leave_mouse_mode();
            }
            ModeId::Keyboard => {
                self.keyboard_state = None;
                self.input_engine.on_leave_keyboard_mode();
            }
            ModeId::Agent => {
                self.release_agent_voice(None);
                self.agent_state = None;
                self.keyboard_state = None;
                self.input_engine.on_leave_keyboard_mode();
            }
            ModeId::Ball => {}
        }

        match next {
            ModeId::Mouse => {
                self.input_engine.on_enter_mouse_mode();
                self.open_trackpad_window(qh);
            }
            ModeId::Keyboard => {
                self.open_keyboard_window(qh);
            }
            ModeId::Agent => {
                self.open_agent_window(qh);
            }
            ModeId::Ball => {}
        }

        if let Some(bw) = &mut self.ball_win {
            bw.needs_redraw = true;
        }
    }

    fn switch_to_mode(&mut self, target: ModeId, qh: &QueueHandle<Self>) {
        let prev = self.modes.current();
        let next = self.modes.set_mode(target);
        self.apply_mode_transition(prev, next, qh);
    }

    fn cycle_next_mode(&mut self, qh: &QueueHandle<Self>) {
        let prev = self.modes.current();
        let next = self.modes.advance();
        self.apply_mode_transition(prev, next, qh);
    }

    /// 单击悬浮球：
    /// - "last" 模式：悬浮球态下直达上次使用的面板（无记录则取第一个面板形态）；面板态下收起回悬浮球
    /// - "cycle" 模式：保持旧版按 modes 顺序循环切换
    fn handle_ball_tap(&mut self, qh: &QueueHandle<Self>) {
        if self.config.ball_tap_mode.eq_ignore_ascii_case("cycle") {
            self.cycle_next_mode(qh);
            return;
        }
        if self.modes.current() != ModeId::Ball {
            self.switch_to_mode(ModeId::Ball, qh);
            return;
        }
        let target = self
            .persist
            .last_mode
            .filter(|&m| m != ModeId::Ball && self.modes.contains(m))
            .or_else(|| self.modes.first_panel());
        if let Some(mode) = target {
            self.switch_to_mode(mode, qh);
        } else {
            self.cycle_next_mode(qh);
        }
    }

    /// 解析设置中的默认键盘形态：优先使用 default_keyboard 配置，未启用时回退到另一块已启用键盘
    fn resolve_default_keyboard_mode(&self) -> Option<ModeId> {
        let primary = if self.config.default_keyboard.eq_ignore_ascii_case("keyboard") {
            ModeId::Keyboard
        } else {
            ModeId::Agent
        };
        if self.modes.contains(primary) {
            return Some(primary);
        }
        let fallback = if primary == ModeId::Keyboard {
            ModeId::Agent
        } else {
            ModeId::Keyboard
        };
        if self.modes.contains(fallback) {
            return Some(fallback);
        }
        None
    }

    fn open_keyboard_window(&mut self, qh: &QueueHandle<Self>) {
        let sc_count = self.config.keyboard.shortcuts.len();
        let show_mouse_switch = self.modes.contains(ModeId::Mouse);
        let show_agent_switch = self.modes.contains(ModeId::Agent);
        let init_scale = KeyboardLayout::clamp_scale_for_screen(
            self.persist
                .keyboard_scale
                .unwrap_or(self.config.keyboard.scale),
            self.screen_w,
            self.screen_h,
            sc_count,
            show_mouse_switch,
        );
        let layout = KeyboardLayout::compute(init_scale, sc_count, show_mouse_switch)
            .with_agent_switch(show_agent_switch)
            .with_settings(true);

        let default_kx = ((self.screen_w as i32 - layout.width as i32) / 2).max(6);
        let default_ky = (self.screen_h as i32 - layout.height as i32 - 26).max(6);
        let (kx, ky) = match (self.persist.keyboard_x, self.persist.keyboard_y) {
            (Some(px), Some(py)) => self.clamp_keyboard_pos(px, py, layout.width, layout.height),
            _ => self.clamp_keyboard_pos(default_kx, default_ky, layout.width, layout.height),
        };

        let Some(win) = self.create_overlay_window(
            SurfaceRole::Keyboard,
            "gesturegear-keyboard",
            qh,
            kx,
            ky,
            layout.width,
            layout.height,
        ) else {
            return;
        };

        self.keyboard_state = Some(KeyboardState {
            window: win,
            layout,
            modifiers: ModifierBank::default(),
            touches: HashMap::new(),
            header_grab: None,
            resize_grab: None,
            repeat_state: None,
            shortcut_flash: None,
            aux_config_input: false,
        });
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
                self.persist.keyboard_scale = Some(kb_ref.layout.scale);
                self.persist.keyboard_x = Some(kb_ref.window.pos.target_x);
                self.persist.keyboard_y = Some(kb_ref.window.pos.target_y);
                self.persist.save();
            }
            return;
        }

        let new_layout = KeyboardLayout::compute(clamped_scale, sc_count, show_mouse_switch)
            .with_agent_switch(show_agent_switch)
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
            self.persist.keyboard_scale = Some(clamped_scale);
            self.persist.keyboard_x = Some(nx);
            self.persist.keyboard_y = Some(ny);
            self.persist.save();
        }
    }

    fn open_agent_window(&mut self, qh: &QueueHandle<Self>) {
        let show_kb_switch = self.modes.contains(ModeId::Keyboard);
        let show_mouse_switch = self.modes.contains(ModeId::Mouse);
        let p_count = self.config.agent.profiles.len().max(1);
        let profile_idx = self.persist.agent_profile_idx.unwrap_or(0).min(p_count - 1);

        let init_scale = AgentPadLayout::clamp_scale_for_screen(
            &self.config.agent,
            self.persist.agent_scale.unwrap_or(self.config.agent.scale),
            self.screen_w,
            self.screen_h,
        );
        let layout = AgentPadLayout::compute(
            &self.config.agent,
            init_scale,
            profile_idx,
            show_kb_switch,
            show_mouse_switch,
        );

        let (default_ax, default_ay) = if let Some(bw) = &self.ball_win {
            let bx = bw.pos.active_x;
            let by = bw.pos.active_y;
            let bsize = self.ball_surface_size() as i32;
            let ax = if bx > (self.screen_w as i32) / 2 {
                bx - layout.width as i32 - 14
            } else {
                bx + bsize + 14
            };
            let ay = by - (layout.height as i32) / 3;
            self.clamp_keyboard_pos(ax, ay, layout.width, layout.height)
        } else {
            self.clamp_keyboard_pos(
                (self.screen_w as i32 - layout.width as i32 - 60).max(6),
                (self.screen_h as i32 - layout.height as i32 - 50).max(6),
                layout.width,
                layout.height,
            )
        };

        let (ax, ay) = match (self.persist.agent_x, self.persist.agent_y) {
            (Some(px), Some(py)) => self.clamp_keyboard_pos(px, py, layout.width, layout.height),
            _ => (default_ax, default_ay),
        };

        let Some(win) = self.create_overlay_window(
            SurfaceRole::Agent,
            "gesturegear-agent",
            qh,
            ax,
            ay,
            layout.width,
            layout.height,
        ) else {
            return;
        };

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
        });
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
                self.persist.agent_scale = Some(ag_ref.layout.scale);
                self.persist.agent_x = Some(ag_ref.window.pos.target_x);
                self.persist.agent_y = Some(ag_ref.window.pos.target_y);
                self.persist.save();
            }
            return;
        }

        let p_idx = ag_ref.profile_idx;
        let new_layout = AgentPadLayout::compute(
            &self.config.agent,
            clamped_scale,
            p_idx,
            show_kb_switch,
            show_mouse_switch,
        );
        let cur_x = ag_ref.window.pos.target_x;
        let cur_y = ag_ref.window.pos.target_y;
        let (nx, ny) = self.clamp_keyboard_pos(cur_x, cur_y, new_layout.width, new_layout.height);

        if let Some(ag) = &mut self.agent_state {
            let nw = new_layout.width;
            let nh = new_layout.height;
            ag.layout = new_layout;
            ag.window.request_resize_and_move(nw, nh, nx, ny);
            ag.window.needs_redraw = true;
        }

        if persist_immediately {
            self.persist.agent_scale = Some(clamped_scale);
            self.persist.agent_x = Some(nx);
            self.persist.agent_y = Some(ny);
            self.persist.save();
        }
    }

    fn switch_agent_profile(&mut self, new_idx: usize) {
        let p_count = self.config.agent.profiles.len();
        if p_count == 0 || new_idx >= p_count {
            return;
        }
        let show_kb_switch = self.modes.contains(ModeId::Keyboard);
        let show_mouse_switch = self.modes.contains(ModeId::Mouse);
        if let Some(ag) = &mut self.agent_state {
            if ag.profile_idx == new_idx {
                return;
            }
            ag.profile_idx = new_idx;
            ag.repeat_state = None;
            ag.card_flash = None;
            ag.layout = AgentPadLayout::compute(
                &self.config.agent,
                ag.layout.scale,
                new_idx,
                show_kb_switch,
                show_mouse_switch,
            );
            ag.window.needs_redraw = true;
        }
        self.persist.agent_profile_idx = Some(new_idx);
        self.persist.save();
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
        let show_mouse_switch = self.modes.contains(ModeId::Mouse);
        let Some(ag) = &self.agent_state else {
            return;
        };
        let scale = ag.layout.scale;
        let pidx = ag.profile_idx;
        let cur_x = ag.window.pos.target_x;
        let cur_y = ag.window.pos.target_y;
        let new_layout = AgentPadLayout::compute(
            &self.config.agent,
            scale,
            pidx,
            show_kb_switch,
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

    fn open_agent_config_ui(&mut self, _qh: &QueueHandle<Self>) {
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
        cu.ensure_indices(&self.config.agent);
        if let Some(ag) = &mut self.agent_state {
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
    }

    fn open_config_text_keyboard(&mut self, qh: &QueueHandle<Self>) {
        if self
            .keyboard_state
            .as_ref()
            .map(|k| k.aux_config_input)
            .unwrap_or(false)
        {
            if let Some(kb) = &mut self.keyboard_state {
                kb.window.needs_redraw = true;
            }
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
            modifiers: ModifierBank::default(),
            touches: HashMap::new(),
            header_grab: None,
            resize_grab: None,
            repeat_state: None,
            shortcut_flash: None,
            aux_config_input: true,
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
        self.keyboard_state = None;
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
        let _ = qh;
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

    fn open_trackpad_window(&mut self, qh: &QueueHandle<Self>) {
        let default_kb = self.resolve_default_keyboard_mode();
        let show_kb_switch = default_kb.is_some();
        let init_scale = TrackpadZones::clamp_scale_for_screen(
            &self.config.trackpad,
            self.persist
                .trackpad_scale
                .unwrap_or(self.config.trackpad.scale),
            self.screen_w,
            self.screen_h,
        );
        let zones = TrackpadZones::compute_with_switches(
            &self.config.trackpad,
            init_scale,
            show_kb_switch,
        );
        let tw = zones.width.round() as u32;
        let th = zones.height.round() as u32;

        // 默认出现在悬浮球内侧顺手位置（若有历史拖动位置则优先恢复）
        let (default_tx, default_ty) = if let Some(bw) = &self.ball_win {
            let bx = bw.pos.active_x;
            let by = bw.pos.active_y;
            let bsize = self.ball_surface_size() as i32;
            let tx = if bx > (self.screen_w as i32) / 2 {
                bx - tw as i32 - 14
            } else {
                bx + bsize + 14
            };
            let ty = by - (th as i32) / 3;
            self.clamp_rect_pos(tx, ty, tw as i32, th as i32)
        } else {
            self.clamp_rect_pos(
                self.screen_w as i32 - tw as i32 - 90,
                self.screen_h as i32 - th as i32 - 80,
                tw as i32,
                th as i32,
            )
        };

        let (tx, ty) = match (self.persist.trackpad_x, self.persist.trackpad_y) {
            (Some(px), Some(py)) => {
                self.clamp_rect_pos(px, py, tw as i32, th as i32)
            }
            _ => (default_tx, default_ty),
        };

        let Some(win) = self.create_overlay_window(
            SurfaceRole::Trackpad,
            "gesturegear-trackpad",
            qh,
            tx,
            ty,
            tw,
            th,
        ) else {
            return;
        };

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
            double_tap_dragging: false,
            btn_left_finger_held: false,
            right_flash_until: None,
            touch_indicator: None,
        });
    }

    fn apply_trackpad_scale(&mut self, desired_scale: f32, persist_immediately: bool) {
        let default_kb = self.resolve_default_keyboard_mode();
        let show_kb_switch = default_kb.is_some();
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
                self.persist.trackpad_scale = Some(clamped_scale);
                self.persist.trackpad_x = Some(tp_ref.window.pos.target_x);
                self.persist.trackpad_y = Some(tp_ref.window.pos.target_y);
                self.persist.save();
            }
            return;
        }

        let new_zones = TrackpadZones::compute_with_switches(
            &self.config.trackpad,
            clamped_scale,
            show_kb_switch,
        );
        let cur_x = tp_ref.window.pos.target_x;
        let cur_y = tp_ref.window.pos.target_y;
        let nw = new_zones.width.round() as u32;
        let nh = new_zones.height.round() as u32;
        let (nx, ny) =
            self.clamp_rect_pos(cur_x, cur_y, nw as i32, nh as i32);

        if let Some(tp) = &mut self.trackpad_state {
            tp.zones = new_zones;
            tp.window.request_resize_and_move(nw, nh, nx, ny);
            tp.window.needs_redraw = true;
        }

        if persist_immediately {
            self.persist.trackpad_scale = Some(clamped_scale);
            self.persist.trackpad_x = Some(nx);
            self.persist.trackpad_y = Some(ny);
            self.persist.save();
        }
    }

    fn open_settings_window(&mut self, qh: &QueueHandle<Self>) {
        if let Some(st) = &mut self.settings_state {
            st.window.needs_redraw = true;
            return;
        }
        let layout = SettingsUiLayout::compute(self.screen_w, self.screen_h);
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
            touches: HashMap::new(),
            header_grab: None,
        });
    }

    fn close_settings_window(&mut self) {
        self.settings_state = None;
    }

    fn on_settings_touch_down(&mut self, id: i32, lx: f64, ly: f64) {
        self.touch_activity();
        if let Some(st) = &mut self.settings_state {
            let hit = st.layout.hit_test(lx, ly);
            if hit == SettingsHit::HeaderDrag {
                st.header_grab = Some((st.window.pos.active_x, st.window.pos.active_y, lx, ly));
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
        let (base_x, base_y) = if id >= 0 {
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

    fn on_settings_touch_up(&mut self, id: i32, qh: &QueueHandle<Self>) {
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
            let mut changed = false;
            match hit {
                SettingsHit::DefaultKeyboardKeyboard => {
                    if self.config.default_keyboard != "keyboard" {
                        self.config.default_keyboard = "keyboard".into();
                        changed = true;
                    }
                }
                SettingsHit::DefaultKeyboardAgent => {
                    if self.config.default_keyboard != "agent" {
                        self.config.default_keyboard = "agent".into();
                        changed = true;
                    }
                }
                SettingsHit::RestoreOn => {
                    if !self.config.restore_last_mode {
                        self.config.restore_last_mode = true;
                        changed = true;
                    }
                }
                SettingsHit::RestoreOff => {
                    if self.config.restore_last_mode {
                        self.config.restore_last_mode = false;
                        changed = true;
                    }
                }
                SettingsHit::TapLast => {
                    if self.config.ball_tap_mode != "last" {
                        self.config.ball_tap_mode = "last".into();
                        changed = true;
                    }
                }
                SettingsHit::TapCycle => {
                    if self.config.ball_tap_mode != "cycle" {
                        self.config.ball_tap_mode = "cycle".into();
                        changed = true;
                    }
                }
                _ => {}
            }
            if changed {
                self.save_config_file();
                if let Some(st) = &mut self.settings_state {
                    st.window.needs_redraw = true;
                }
                if let Some(tp) = &mut self.trackpad_state {
                    tp.window.needs_redraw = true;
                }
            }
            if let Some(st) = &mut self.settings_state {
                st.window.needs_redraw = true;
            }
        }
        if close {
            self.close_settings_window();
        }
        if open_agent_config {
            self.close_settings_window();
            self.switch_to_mode(ModeId::Agent, qh);
            self.open_agent_config_ui(qh);
        }
    }

    #[allow(dead_code)]
    fn on_settings_touch_cancel(&mut self) {
        if let Some(st) = &mut self.settings_state {
            st.touches.clear();
            st.header_grab = None;
            st.window.needs_redraw = true;
        }
    }

    // ====================== 悬浮球触控 / 鼠标输入处理 ======================

    fn on_ball_press(&mut self, touch_id: Option<i32>, lx: f64, ly: f64) {
        self.touch_activity();

        // 若轮盘处于松手粘滞展开态，再次点悬浮球则直接收起轮盘
        if self.radial_state.as_ref().map(|r| r.sticky).unwrap_or(false) {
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
                let (base_x, base_y) = if touch_id.is_some() {
                    (origin_win_x, origin_win_y)
                } else {
                    (cur_active_x, cur_active_y)
                };
                let gx = base_x as f64 + lx;
                let gy = base_y as f64 + ly;
                let dist = ((gx - start_global_x).powi(2) + (gy - start_global_y).powi(2)).sqrt();
                if dist >= self.config.drag_threshold_px {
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
                }
            }
            BallGesture::Dragging {
                touch_id: active_tid,
                origin_win_x,
                origin_win_y,
                grab_offset_x,
                grab_offset_y,
            } if active_tid == touch_id => {
                let (base_x, base_y) = if touch_id.is_some() {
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
            }
            BallGesture::RadialHold {
                touch_id: active_tid,
                origin_win_x,
                origin_win_y,
            } if active_tid == touch_id => {
                let (base_x, base_y) = if touch_id.is_some() {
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
                // 短按：悬浮球态直达上次使用的面板 / 面板态收起回悬浮球
                // （config.ball_tap_mode = "cycle" 时恢复旧版循环切换）
                self.ball_gesture = BallGesture::Idle;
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
                    if Self::is_mode_picker_action(&act) {
                        self.open_mode_picker(qh);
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

    fn on_trackpad_touch_down(
        &mut self,
        id: i32,
        lx: f64,
        ly: f64,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        self.touch_activity();
        if self.radial_state.is_some() {
            self.close_radial_menu();
        }
        let Some(tp) = &mut self.trackpad_state else {
            return;
        };

        let zone = tp.zones.hit_test(lx, ly);
        let gx = tp.window.pos.active_x as f64 + lx;
        let gy = tp.window.pos.active_y as f64 + ly;
        let now = Instant::now();

        match zone {
            TrackpadHit::HeaderDrag => {
                tp.header_grab = Some((tp.window.pos.active_x, tp.window.pos.active_y, lx, ly));
            }
            TrackpadHit::BtnLeft => {
                if self.input_engine.drag_locked {
                    self.input_engine.toggle_drag_lock();
                } else {
                    tp.btn_left_finger_held = true;
                    self.input_engine.set_left_button(true);
                }
                tp.window.needs_redraw = true;
                if let Some(bw) = &mut self.ball_win {
                    bw.needs_redraw = true;
                }
            }
            TrackpadHit::BtnDragLock => {
                self.input_engine.toggle_drag_lock();
                tp.window.needs_redraw = true;
                if let Some(bw) = &mut self.ball_win {
                    bw.needs_redraw = true;
                }
            }
            TrackpadHit::BtnRight => {
                self.input_engine.click_button(BTN_RIGHT);
                tp.right_flash_until = Some(now + Duration::from_millis(140));
                tp.window.needs_redraw = true;
            }
            TrackpadHit::MainPad => {
                tp.touch_indicator = Some((lx as f32, ly as f32));
                tp.window.needs_redraw = true;

                // 检查双击拖拽手势（单指刚轻触后 280ms 内再次按下）
                if let Some((last_t, tap_x, tap_y)) = tp.last_single_tap {
                    let dt = now.duration_since(last_t);
                    let dpos = ((lx - tap_x).powi(2) + (ly - tap_y).powi(2)).sqrt();
                    if dt <= Duration::from_millis(280) && dpos <= 28.0 {
                        tp.double_tap_dragging = true;
                        self.input_engine.set_left_button(true);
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
        if pad_fingers.len() == 2 {
            if tp.double_tap_dragging {
                tp.double_tap_dragging = false;
                if !self.input_engine.drag_locked && !tp.btn_left_finger_held {
                    self.input_engine.set_left_button(false);
                }
            }
            let cx = (pad_fingers[0].0 + pad_fingers[1].0) * 0.5;
            let cy = (pad_fingers[0].1 + pad_fingers[1].1) * 0.5;
            tp.two_finger_gesture = true;
            tp.two_finger_start = Some(now);
            tp.two_finger_last_center = Some((cx, cy));
            tp.two_finger_moved = 0.0;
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
            TrackpadHit::HeaderDrag => {
                if let Some((orig_x, orig_y, ox, oy)) = tp.header_grab {
                    let (base_x, base_y) = if id >= 0 {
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
                    let (base_x, base_y) = if id >= 0 {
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
            }
            TrackpadHit::MainPad => {
                let pad_fingers: Vec<(f64, f64)> = tp
                    .touches
                    .values()
                    .filter(|p| p.zone == TrackpadHit::MainPad)
                    .map(|p| (p.last_lx, p.last_ly))
                    .collect();

                if pad_fingers.len() >= 2 {
                    let cx = (pad_fingers[0].0 + pad_fingers[1].0) * 0.5;
                    let cy = (pad_fingers[0].1 + pad_fingers[1].1) * 0.5;
                    if let Some((prev_cx, prev_cy)) = tp.two_finger_last_center {
                        let cdx = cx - prev_cx;
                        let cdy = cy - prev_cy;
                        tp.two_finger_moved += (cdx * cdx + cdy * cdy).sqrt();
                        let sign = if self.config.trackpad.natural_scroll {
                            -1.0
                        } else {
                            1.0
                        };
                        let sp = self.config.trackpad.scroll_speed * 1.25;
                        self.input_engine.scroll(cdx * sign * sp, cdy * sign * sp);
                    }
                    tp.two_finger_last_center = Some((cx, cy));
                    tp.touch_indicator = Some((cx as f32, cy as f32));
                    tp.window.needs_redraw = true;
                } else if !tp.two_finger_gesture {
                    tp.touch_indicator = Some((lx as f32, ly as f32));
                    tp.window.needs_redraw = true;
                    self.input_engine.move_pointer_accel(
                        dx,
                        dy,
                        self.config.trackpad.sensitivity,
                        self.config.trackpad.acceleration,
                    );
                }
            }
            _ => {}
        }

        if let Some(sc) = target_scale {
            self.apply_trackpad_scale(sc, false);
        }
    }

    fn on_trackpad_touch_up(&mut self, id: i32, qh: &QueueHandle<Self>) {
        self.touch_activity();
        let mut should_collapse = false;
        let mut target_mode: Option<ModeId> = None;
        let mut scale_request: Option<f32> = None;
        let mut save_trackpad_pos: Option<(i32, i32, f32)> = None;
        let mut open_settings = false;
        let step = self.config.trackpad.scale_step.clamp(0.04, 0.35);
        let default_scale = self.config.trackpad.scale;
        let default_kb_mode = self.resolve_default_keyboard_mode();

        if let Some(tp) = &mut self.trackpad_state {
            let Some(pt) = tp.touches.remove(&id) else {
                return;
            };
            let now = Instant::now();
            let elapsed = now.duration_since(pt.down_at);

            match pt.zone {
                TrackpadHit::CloseBtn => {
                    if pt.max_move < 18.0 {
                        should_collapse = true;
                    }
                }
                TrackpadHit::SwitchKeyboardBtn => {
                    if pt.max_move < 20.0 {
                        target_mode = default_kb_mode;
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
                    save_trackpad_pos = Some((
                        tp.window.pos.target_x,
                        tp.window.pos.target_y,
                        tp.zones.scale as f32,
                    ));
                }
                TrackpadHit::ResizeHandle => {
                    tp.resize_grab = None;
                    tp.window.needs_redraw = true;
                    save_trackpad_pos = Some((
                        tp.window.pos.target_x,
                        tp.window.pos.target_y,
                        tp.zones.scale as f32,
                    ));
                }
                TrackpadHit::BtnLeft => {
                    tp.btn_left_finger_held = false;
                    if !self.input_engine.drag_locked {
                        self.input_engine.set_left_button(false);
                    }
                    tp.window.needs_redraw = true;
                }
                TrackpadHit::ScrollStrip => {
                    self.input_engine.scroll_stop();
                }
                TrackpadHit::MainPad => {
                    let remaining_pad_fingers = tp
                        .touches
                        .values()
                        .filter(|p| p.zone == TrackpadHit::MainPad)
                        .count();

                    if remaining_pad_fingers == 0 {
                        tp.touch_indicator = None;
                        tp.window.needs_redraw = true;

                        if tp.two_finger_gesture {
                            // 双指同时释放：若移动极小且时间短 -> 触发右键点击
                            if let Some(t2) = tp.two_finger_start {
                                if now.duration_since(t2) <= Duration::from_millis(260)
                                    && tp.two_finger_moved < 12.0
                                {
                                    self.input_engine.click_button(BTN_RIGHT);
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
                        } else if elapsed <= Duration::from_millis(230) && pt.max_move < 9.0 {
                            // 单指轻触触控板 -> 左键单击
                            self.input_engine.click_button(BTN_LEFT);
                            tp.last_single_tap = Some((now, pt.start_lx, pt.start_ly));
                            if let Some(bw) = &mut self.ball_win {
                                bw.needs_redraw = true;
                            }
                        }
                    } else if remaining_pad_fingers == 1 {
                        tp.two_finger_last_center = None;
                    }
                }
                TrackpadHit::BtnDragLock
                | TrackpadHit::BtnRight
                | TrackpadHit::Background => {}
            }
        }

        if let Some(sc) = scale_request {
            self.apply_trackpad_scale(sc, true);
        }
        if let Some((tx, ty, sc)) = save_trackpad_pos {
            self.persist.trackpad_x = Some(tx);
            self.persist.trackpad_y = Some(ty);
            self.persist.trackpad_scale = Some(sc);
            self.persist.save();
        }
        if open_settings {
            self.open_settings_window(qh);
        }
        if let Some(mode) = target_mode {
            self.switch_to_mode(mode, qh);
        }
        if should_collapse {
            self.switch_to_mode(ModeId::Ball, qh);
        }
    }

    // ====================== 悬浮可缩放 87 键虚拟键盘输入处理 ======================

    fn on_keyboard_touch_down(
        &mut self,
        id: i32,
        lx: f64,
        ly: f64,
        conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        self.touch_activity();
        if self.radial_state.is_some() {
            self.close_radial_menu();
        }

        let aux_input = self
            .keyboard_state
            .as_ref()
            .map(|kb| kb.aux_config_input)
            .unwrap_or(false);
        let mut shortcut_action: Option<String> = None;
        let mut sync_mods: Option<(u32, u32)> = None;
        let mut press_key: Option<(u32, u32, u32)> = None;
        let mut text_op: Option<TextOp> = None;
        let mut redraw_ball = false;
        let repeat_delay = Duration::from_millis(self.config.keyboard.repeat_delay_ms.max(120));

        if let Some(kb) = &mut self.keyboard_state {
            let hit = kb.layout.hit_test(lx, ly);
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
                    if !kb.aux_config_input {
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
                        if kb.aux_config_input {
                            // 配置界面文本输入：按键仅改写当前编辑字段，不注入到外部应用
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
                                    sync_mods = Some((
                                        kb.modifiers.live_held_depressed_mask(),
                                        kb.modifiers.locked_caps_mask(),
                                    ));
                                    redraw_ball = true;
                                }
                                KeyKind::CapsLock => {
                                    kb.modifiers.toggle_caps_lock();
                                    sync_mods = Some((
                                        kb.modifiers.live_held_depressed_mask(),
                                        kb.modifiers.locked_caps_mask(),
                                    ));
                                    redraw_ball = true;
                                }
                                KeyKind::Alpha(_)
                                | KeyKind::Dual
                                | KeyKind::Function
                                | KeyKind::Action => {
                                    let dep = kb.modifiers.effective_depressed_mask();
                                    let locked = kb.modifiers.locked_caps_mask();
                                    press_key = Some((dep, locked, spec.keycode));
                                    kb.modifiers.consume_after_normal_key();
                                    if spec.repeatable {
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
                | KeyboardHit::SettingsBtn
                | KeyboardHit::Background => {}
            }

            kb.touches.insert(
                id,
                KeyboardTouchPoint {
                    hit,
                    start_lx: lx,
                    start_ly: ly,
                    start_global_x: gx,
                    start_global_y: gy,
                    max_move: 0.0,
                },
            );
        }

        if !aux_input {
            if let Some((dep, locked)) = sync_mods {
                self.input_engine.sync_vk_modifiers(dep, locked);
            }
            if let Some((dep, locked, keycode)) = press_key {
                self.input_engine.vk_key_down(dep, locked, keycode);
            }
            if let Some(act) = shortcut_action {
                let voice_key = self.config.agent.voice_key.clone();
                execute_action(&act, &mut self.input_engine, conn, &voice_key);
            }
        }
        if let Some(op) = text_op {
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
                        let bx = if id >= 0 { orig_x } else { active_x };
                        let by = if id >= 0 { orig_y } else { active_y };
                        let gx = bx as f64 + lx;
                        let gy = by as f64 + ly;
                        ((gx - pt.start_global_x).powi(2) + (gy - pt.start_global_y).powi(2)).sqrt()
                    } else {
                        ((lx - pt.start_lx).powi(2) + (ly - pt.start_ly).powi(2)).sqrt()
                    }
                }
                KeyboardHit::ResizeHandle => {
                    if let Some(grab) = resize_grab {
                        let bx = if id >= 0 { grab.orig_win_x } else { active_x };
                        let by = if id >= 0 { grab.orig_win_y } else { active_y };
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
                        let (base_x, base_y) = if id >= 0 {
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
                        let (base_x, base_y) = if id >= 0 {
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
        let mut target_mode: Option<ModeId> = None;
        let mut scale_request: Option<f32> = None;
        let mut save_pos_and_scale: Option<(i32, i32, f32)> = None;
        let mut sync_mods: Option<(u32, u32)> = None;
        let mut release_key: Option<(u32, u32, u32)> = None;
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
                            target_mode = Some(ModeId::Ball);
                        }
                    }
                }
                KeyboardHit::SwitchMouseBtn => {
                    if pt.max_move < 20.0 && !kb.aux_config_input {
                        target_mode = Some(ModeId::Mouse);
                    }
                }
                KeyboardHit::SwitchAgentBtn => {
                    if pt.max_move < 20.0 && !kb.aux_config_input {
                        target_mode = Some(ModeId::Agent);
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
                        save_pos_and_scale = Some((
                            kb.window.pos.target_x,
                            kb.window.pos.target_y,
                            kb.layout.scale,
                        ));
                    }
                }
                KeyboardHit::ResizeHandle => {
                    kb.resize_grab = None;
                    kb.window.needs_redraw = true;
                    if !kb.aux_config_input {
                        save_pos_and_scale = Some((
                            kb.window.pos.target_x,
                            kb.window.pos.target_y,
                            kb.layout.scale,
                        ));
                    }
                }
                KeyboardHit::Key(k_idx) => {
                    kb.window.needs_redraw = true;
                    if let Some(spec) = KEYS_87.get(k_idx).copied() {
                        match spec.kind {
                            KeyKind::Modifier(mk) => {
                                kb.modifiers.on_mod_release(mk, Instant::now());
                                sync_mods = Some((
                                    kb.modifiers.live_held_depressed_mask(),
                                    kb.modifiers.locked_caps_mask(),
                                ));
                                redraw_ball = true;
                            }
                            KeyKind::CapsLock => {}
                            KeyKind::Alpha(_)
                            | KeyKind::Dual
                            | KeyKind::Function
                            | KeyKind::Action => {
                                if !kb.aux_config_input {
                                    let still_held = kb.touches.values().any(|other| {
                                        if let KeyboardHit::Key(oi) = other.hit {
                                            KEYS_87
                                                .get(oi)
                                                .map(|os| os.keycode == spec.keycode)
                                                .unwrap_or(false)
                                        } else {
                                            false
                                        }
                                    });
                                    if !still_held {
                                        release_key = Some((
                                            kb.modifiers.live_held_depressed_mask(),
                                            kb.modifiers.locked_caps_mask(),
                                            spec.keycode,
                                        ));
                                    }
                                }
                            }
                        }
                    }
                }
                KeyboardHit::Shortcut(_) | KeyboardHit::Background => {}
            }
        }

        if !aux_input {
            if let Some((dep, locked)) = sync_mods {
                self.input_engine.sync_vk_modifiers(dep, locked);
            }
            if let Some((dep, locked, keycode)) = release_key {
                self.input_engine.vk_key_up(dep, locked, keycode);
            }
        }
        if redraw_ball {
            if let Some(bw) = &mut self.ball_win {
                bw.needs_redraw = true;
            }
        }
        if let Some((kx, ky, ks)) = save_pos_and_scale {
            self.persist.keyboard_x = Some(kx);
            self.persist.keyboard_y = Some(ky);
            self.persist.keyboard_scale = Some(ks);
            self.persist.save();
        }
        if let Some(desired) = scale_request {
            self.apply_keyboard_scale(desired, true);
        }
        if close_aux_text {
            self.finish_agent_config_text_edit();
        }
        if open_settings {
            self.open_settings_window(qh);
        }
        if let Some(mode) = target_mode {
            self.switch_to_mode(mode, qh);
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
        if self.radial_state.is_some() {
            self.close_radial_menu();
        }

        let mut card_action: Option<String> = None;
        let mut voice_down = false;
        let mut toggle_config = false;
        let mut config_hit: Option<ConfigHit> = None;
        let repeat_delay = Duration::from_millis(self.config.agent.repeat_delay_ms.max(120));

        if let Some(ag) = &mut self.agent_state {
            let raw_hit = ag.layout.hit_test(lx, ly);
            let mut hit = raw_hit;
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
                    if let Some(card) = ag.layout.cards.get(c_idx) {
                        ag.card_flash = Some((c_idx, now + Duration::from_millis(150)));
                        ag.window.needs_redraw = true;
                        let act = card.action.clone();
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
                AgentHit::VoiceBtn => {
                    ag.voice_flash = Some(now + Duration::from_millis(180));
                    ag.window.needs_redraw = true;
                    ag.voice_touch_id = Some(id);
                    voice_down = true;
                }
                AgentHit::ConfigBtn => {
                    toggle_config = true;
                }
                AgentHit::ProfileTab(_)
                | AgentHit::SwitchKeyboardBtn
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
            let voice_key = self.config.agent.voice_key.clone();
            if !press_voice_key(&mut self.input_engine, conn, &voice_key) {
                if let Some(ag) = &mut self.agent_state {
                    ag.voice_touch_id = None;
                    ag.window.needs_redraw = true;
                }
            }
        }
        if toggle_config {
            let is_open = self
                .agent_state
                .as_ref()
                .and_then(|ag| ag.config_ui.as_ref())
                .is_some();
            if is_open {
                self.close_agent_config_ui(qh);
            } else {
                self.open_agent_config_ui(qh);
            }
        }
        if let Some(act) = card_action {
            if !act.trim().is_empty() {
                let voice_key = self.config.agent.voice_key.clone();
                execute_action(&act, &mut self.input_engine, conn, &voice_key);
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
                        let bx = if id >= 0 { orig_x } else { active_x };
                        let by = if id >= 0 { orig_y } else { active_y };
                        ((bx as f64 + lx - pt.start_global_x).powi(2)
                            + (by as f64 + ly - pt.start_global_y).powi(2))
                        .sqrt()
                    } else {
                        ((lx - pt.start_lx).powi(2) + (ly - pt.start_ly).powi(2)).sqrt()
                    }
                }
                AgentHit::ResizeHandle => {
                    if let Some(grab) = resize_grab {
                        let bx = if id >= 0 { grab.orig_win_x } else { active_x };
                        let by = if id >= 0 { grab.orig_win_y } else { active_y };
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
                        let (bx, by) = if id >= 0 {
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
                        let (bx, by) = if id >= 0 {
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
        let mut target_mode: Option<ModeId> = None;
        let mut target_profile: Option<usize> = None;
        let mut scale_request: Option<f32> = None;
        let mut save_pos_and_scale: Option<(i32, i32, f32)> = None;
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
                        target_mode = Some(ModeId::Ball);
                    }
                }
                AgentHit::SwitchKeyboardBtn => {
                    if pt.max_move < 20.0 {
                        target_mode = Some(ModeId::Keyboard);
                    }
                }
                AgentHit::SwitchMouseBtn => {
                    if pt.max_move < 20.0 {
                        target_mode = Some(ModeId::Mouse);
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
                    let saved_scale = ag
                        .config_ui
                        .as_ref()
                        .map(|c| c.pre_config_scale)
                        .unwrap_or(ag.layout.scale);
                    save_pos_and_scale = Some((
                        ag.window.pos.target_x,
                        ag.window.pos.target_y,
                        saved_scale,
                    ));
                }
                AgentHit::ResizeHandle => {
                    ag.resize_grab = None;
                    ag.window.needs_redraw = true;
                    let saved_scale = ag
                        .config_ui
                        .as_ref()
                        .map(|c| c.pre_config_scale)
                        .unwrap_or(ag.layout.scale);
                    save_pos_and_scale = Some((
                        ag.window.pos.target_x,
                        ag.window.pos.target_y,
                        saved_scale,
                    ));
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
        if let Some((ax, ay, sc)) = save_pos_and_scale {
            self.persist.agent_x = Some(ax);
            self.persist.agent_y = Some(ay);
            self.persist.agent_scale = Some(sc);
            self.persist.save();
        }
        if let Some(desired) = scale_request {
            self.apply_agent_scale(desired, true);
        }
        if open_settings {
            self.open_settings_window(qh);
        }
        if let Some(mode) = target_mode {
            // 若配置界面中仍有正在编辑的字段，先提交保存再切换形态
            if self
                .agent_state
                .as_ref()
                .and_then(|ag| ag.config_ui.as_ref())
                .is_some()
            {
                self.finish_agent_config_text_edit();
            }
            self.switch_to_mode(mode, qh);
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
}

// ====================== macOS 事件派发实现 ======================

#[cfg(target_os = "macos")]
impl AppState {
    fn mac_window_origin(&self, role: SurfaceRole, win_id: u64) -> Option<(i32, i32)> {
        let win = match role {
            SurfaceRole::Ball => self.ball_win.as_ref()?,
            SurfaceRole::Radial => &self.radial_state.as_ref()?.window,
            SurfaceRole::Trackpad => &self.trackpad_state.as_ref()?.window,
            SurfaceRole::Keyboard => &self.keyboard_state.as_ref()?.window,
            SurfaceRole::Agent => &self.agent_state.as_ref()?.window,
            SurfaceRole::Settings => &self.settings_state.as_ref()?.window,
        };
        if win.win_id == win_id {
            Some((win.pos.active_x, win.pos.active_y))
        } else {
            None
        }
    }

    pub fn handle_macos_event(
        &mut self,
        ev: crate::macos::GgMacRawEvent,
        conn: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        use crate::macos::{
            GG_EV_EXTERNAL_MOUSE_DOWN, GG_EV_MOUSE_DOWN, GG_EV_MOUSE_DRAGGED, GG_EV_MOUSE_MOVED,
            GG_EV_MOUSE_UP, GG_EV_RIGHT_MOUSE_DOWN, GG_EV_SCREEN_CHANGED, GG_EV_SCROLL_WHEEL,
            GG_EV_TRAY_OPEN_AGENT_CONFIG, GG_EV_TRAY_OPEN_SETTINGS, GG_EV_TRAY_RESET_POS,
            GG_EV_TRAY_TOGGLE_PANEL,
        };

        match ev.kind {
            GG_EV_TRAY_TOGGLE_PANEL => {
                self.close_radial_menu();
                self.handle_ball_tap(qh);
            }
            GG_EV_TRAY_OPEN_SETTINGS => {
                self.close_radial_menu();
                self.open_settings_window(qh);
            }
            GG_EV_TRAY_OPEN_AGENT_CONFIG => {
                self.close_radial_menu();
                self.close_settings_window();
                self.switch_to_mode(ModeId::Agent, qh);
                self.open_agent_config_ui(qh);
            }
            GG_EV_TRAY_RESET_POS => {
                self.close_radial_menu();
                let last_mode = self.persist.last_mode;
                let profile_idx = self.persist.agent_profile_idx;
                self.persist = PersistentState {
                    last_mode,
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
                let cur = self.modes.current();
                if cur != ModeId::Ball {
                    self.switch_to_mode(ModeId::Ball, qh);
                    self.switch_to_mode(cur, qh);
                }
                if self.settings_state.is_some() {
                    self.close_settings_window();
                    self.open_settings_window(qh);
                }
            }
            GG_EV_EXTERNAL_MOUSE_DOWN => {
                if !self.input_engine.drag_locked && self.mac_pointer_grab.is_none() {
                    self.input_engine.set_external_target(ev.global_x, ev.global_y);
                }
                if self.radial_state.as_ref().map(|r| r.sticky).unwrap_or(false) {
                    self.close_radial_menu();
                }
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
            }
            GG_EV_RIGHT_MOUSE_DOWN => {
                let Some(role) = SurfaceRole::from_u32(ev.role) else {
                    return;
                };
                if self.mac_window_origin(role, ev.win_id).is_none() {
                    return;
                }
                match role {
                    SurfaceRole::Ball => {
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
                    _ => {}
                }
            }
            GG_EV_MOUSE_DOWN => {
                let Some(role) = SurfaceRole::from_u32(ev.role) else {
                    return;
                };
                let Some((wx, wy)) = self.mac_window_origin(role, ev.win_id) else {
                    return;
                };
                let lx = ev.global_x - wx as f64;
                let ly = ev.global_y - wy as f64;
                let is_abs_touch = (ev.flags & 1) != 0;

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
                                self.input_engine.warp_to_target();
                                if !is_abs_touch {
                                    self.input_engine.set_mouse_dissociated(true);
                                }
                                self.mac_pointer_grab = Some(MacPointerGrab::TrackpadMainPad {
                                    win_id: ev.win_id,
                                    virt_lx: lx,
                                    virt_ly: ly,
                                    last_abs_global: (ev.global_x, ev.global_y),
                                });
                            }
                            TrackpadHit::ScrollStrip => {
                                let ret = (ev.global_x, ev.global_y);
                                self.input_engine.warp_to_target();
                                if !is_abs_touch {
                                    self.input_engine.set_mouse_dissociated(true);
                                }
                                self.mac_pointer_grab = Some(MacPointerGrab::ScrollStrip {
                                    role,
                                    win_id: ev.win_id,
                                    virt_lx: lx,
                                    virt_ly: ly,
                                    last_abs_global: ret,
                                    return_cursor: ret,
                                    warped: true,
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
                            self.input_engine.warp_to_target();
                            if !is_abs_touch {
                                self.input_engine.set_mouse_dissociated(true);
                            }
                            self.mac_pointer_grab = Some(MacPointerGrab::ScrollStrip {
                                role,
                                win_id: ev.win_id,
                                virt_lx: lx,
                                virt_ly: ly,
                                last_abs_global: ret,
                                return_cursor: ret,
                                warped: true,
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
                            SurfaceRole::Agent => {
                                self.on_agent_touch_motion(-100, lx, ly, conn, qh)
                            }
                            SurfaceRole::Settings => {
                                self.on_settings_touch_motion(-100, lx, ly, conn, qh)
                            }
                            SurfaceRole::Radial => {}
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
                        // 将触点光晕钳制在主触控矩形内部，避免长距离滑动时光点溢出边框
                        if let Some(tp) = &mut self.trackpad_state {
                            if let Some((ix, iy)) = tp.touch_indicator {
                                let pr = tp.zones.pad_rect;
                                let cx = (ix as f64)
                                    .clamp(pr.0 + 6.0, pr.0 + pr.2 - 6.0)
                                    as f32;
                                let cy = (iy as f64)
                                    .clamp(pr.1 + 6.0, pr.1 + pr.3 - 6.0)
                                    as f32;
                                tp.touch_indicator = Some((cx, cy));
                            }
                        }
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
                            if warped {
                                self.input_engine.warp_to_target();
                            }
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
                    None => {}
                }
            }
            GG_EV_MOUSE_UP => {
                let grab = self.mac_pointer_grab.take();
                self.input_engine.set_mouse_dissociated(false);
                match grab {
                    Some(MacPointerGrab::Standard { role, .. }) => match role {
                        SurfaceRole::Ball => self.on_ball_release(None, conn, qh),
                        SurfaceRole::Trackpad => self.on_trackpad_touch_up(-100, qh),
                        SurfaceRole::Keyboard => self.on_keyboard_touch_up(-100, qh),
                        SurfaceRole::Agent => self.on_agent_touch_up(-100, conn, qh),
                        SurfaceRole::Settings => self.on_settings_touch_up(-100, qh),
                        SurfaceRole::Radial => {}
                    },
                    Some(MacPointerGrab::TrackpadMainPad { .. }) => {
                        self.on_trackpad_touch_up(-100, qh);
                    }
                    Some(MacPointerGrab::ScrollStrip {
                        role,
                        return_cursor,
                        warped,
                        ..
                    }) => {
                        match role {
                            SurfaceRole::Trackpad => self.on_trackpad_touch_up(-100, qh),
                            SurfaceRole::Agent => self.on_agent_touch_up(-100, conn, qh),
                            _ => {}
                        }
                        if warped {
                            self.input_engine.warp_to(return_cursor.0, return_cursor.1);
                        }
                    }
                    None => {}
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
                    if let Some(ag) = &mut state.agent_state {
                        ag.window.needs_redraw = true;
                    }
                    if let Some(st) = &mut state.settings_state {
                        st.window.needs_redraw = true;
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
        if let zxdg_output_v1::Event::LogicalSize { width, height } = event {
            if width > 0 && height > 0 {
                state.screen_w = width as u32;
                state.screen_h = height as u32;
            }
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
                }
                state.render_dirty_surfaces(qh);
                if *role == SurfaceRole::Keyboard {
                    if let Some(kb) = &mut state.keyboard_state {
                        if kb.window.layer_surface.id() == layer_surface.id() {
                            kb.window.flush_chained_resize_after_configure();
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
                        SurfaceRole::Agent => state.agent_state.as_mut().map(|a| &mut a.window),
                        SurfaceRole::Settings => {
                            state.settings_state.as_mut().map(|st| &mut st.window)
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
                    Some(SurfaceRole::Agent) => {
                        state.on_agent_touch_down(id, x, y, conn, qh)
                    }
                    Some(SurfaceRole::Settings) => {
                        state.on_settings_touch_down(id, x, y)
                    }
                    None => {}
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
                    state.on_trackpad_touch_up(id, qh);
                } else if state
                    .keyboard_state
                    .as_ref()
                    .map(|k| k.touches.contains_key(&id))
                    .unwrap_or(false)
                {
                    state.on_keyboard_touch_up(id, qh);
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
                    state.on_settings_touch_up(id, qh);
                }
            }
            wl_touch::Event::Cancel => {
                state.ball_gesture = BallGesture::Idle;
                state.close_radial_menu();
                if let Some(tp) = &mut state.trackpad_state {
                    tp.touches.clear();
                    tp.touch_indicator = None;
                    tp.two_finger_gesture = false;
                    tp.double_tap_dragging = false;
                    tp.header_grab = None;
                    tp.resize_grab = None;
                    tp.btn_left_finger_held = false;
                    tp.window.needs_redraw = true;
                }
                state.on_keyboard_touch_cancel();
                state.on_agent_touch_cancel(conn);
                state.on_settings_touch_cancel();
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
                state.pointer_surface = surface.data::<SurfaceRole>().copied();
                state.pointer_lx = surface_x;
                state.pointer_ly = surface_y;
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
                        Some(SurfaceRole::Agent) => {
                            state.on_agent_touch_motion(-100, surface_x, surface_y, conn, qh);
                        }
                        Some(SurfaceRole::Settings) => {
                            state.on_settings_touch_motion(-100, surface_x, surface_y, conn, qh);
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
                if button == BTN_LEFT {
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
                                Some(SurfaceRole::Agent) => {
                                    state.on_agent_touch_down(-100, lx, ly, conn, qh);
                                }
                                Some(SurfaceRole::Settings) => {
                                    state.on_settings_touch_down(-100, lx, ly);
                                }
                                None => {}
                            }
                        }
                        wl_pointer::ButtonState::Released => {
                            state.pointer_left_down = false;
                            match state.pointer_surface {
                                Some(SurfaceRole::Ball) => state.on_ball_release(None, conn, qh),
                                Some(SurfaceRole::Trackpad) => {
                                    state.on_trackpad_touch_up(-100, qh);
                                }
                                Some(SurfaceRole::Keyboard) => {
                                    state.on_keyboard_touch_up(-100, qh);
                                }
                                Some(SurfaceRole::Agent) => {
                                    state.on_agent_touch_up(-100, conn, qh);
                                }
                                Some(SurfaceRole::Settings) => {
                                    state.on_settings_touch_up(-100, qh);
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
}
