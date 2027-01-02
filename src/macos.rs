use std::collections::VecDeque;
use std::ffi::c_void;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct GgMacRawEvent {
    pub kind: u32,
    pub role: u32,
    pub win_id: u64,
    pub global_x: f64,
    pub global_y: f64,
    pub local_x: f64,
    pub local_y: f64,
    pub delta_x: f64,
    pub delta_y: f64,
    pub width: u32,
    pub height: u32,
    pub scale: i32,
    pub touch_id: i32,
    pub flags: u8,
}

pub const GG_EV_MOUSE_DOWN: u32 = 1;
pub const GG_EV_MOUSE_DRAGGED: u32 = 2;
pub const GG_EV_MOUSE_UP: u32 = 3;
pub const GG_EV_MOUSE_MOVED: u32 = 4;
pub const GG_EV_SCROLL_WHEEL: u32 = 5;
pub const GG_EV_EXTERNAL_MOUSE_DOWN: u32 = 6;
pub const GG_EV_SCREEN_CHANGED: u32 = 7;
pub const GG_EV_RIGHT_MOUSE_DOWN: u32 = 8;
pub const GG_EV_TRAY_TOGGLE_PANEL: u32 = 9;
pub const GG_EV_TRAY_OPEN_SETTINGS: u32 = 10;
pub const GG_EV_TRAY_OPEN_AGENT_CONFIG: u32 = 11;
pub const GG_EV_TRAY_RESET_POS: u32 = 12;
pub const GG_EV_CONTEXT_CHANGED: u32 = 13;
pub const GG_EV_TRAY_OPEN_CONTEXT_CONFIG: u32 = 14;
pub const GG_EV_TRAY_CHECK_UPDATE: u32 = 15;
pub const GG_EV_TRAY_TOGGLE_HIDE_BALL: u32 = 16;
pub const GG_EV_TRAY_MISSION_CONTROL: u32 = 17;
pub const GG_EV_KEY_CAPTURED: u32 = 18;
pub const GG_EV_TOUCH_SELECT_FINISHED: u32 = 19;
pub const GG_EV_EDGE_GESTURE_BEGIN: u32 = 20;
pub const GG_EV_EDGE_GESTURE_UPDATE: u32 = 21;
pub const GG_EV_EDGE_GESTURE_HOLD: u32 = 22;
pub const GG_EV_EDGE_GESTURE_END: u32 = 23;
pub const GG_EV_EDGE_GESTURE_CANCEL: u32 = 24;
pub const GG_EV_TRAY_OPEN_EDGE_SETTINGS: u32 = 25;
pub const GG_EV_TOUCH_CANCEL: u32 = 26;
pub const GG_EV_KEYBOARD_BOUNDS: u32 = 27;
pub const GG_EV_FUNCTION_KEYS_CHANGED: u32 = 28;
pub const GG_EV_TRAY_TOGGLE_AUTOSTART: u32 = 29;
pub const GG_EV_CANCEL_DRAG_LOCK: u32 = 30;
pub const GG_DIRECT_TOUCH: u8 = 2;

pub const GG_EDGE_ROLE_BOTTOM_UP: u32 = 1;
pub const GG_EDGE_ROLE_BOTTOM_HORIZ: u32 = 2;
pub const GG_EDGE_ROLE_FS_WAKE_HINT: u32 = 5;

pub const GG_WIN_ACT_LEFT_HALF: u32 = 1;
pub const GG_WIN_ACT_RIGHT_HALF: u32 = 2;
pub const GG_WIN_ACT_TOP_HALF: u32 = 3;
pub const GG_WIN_ACT_BOTTOM_HALF: u32 = 4;
pub const GG_WIN_ACT_MAXIMIZE_RESTORE: u32 = 5;
pub const GG_WIN_ACT_CENTER: u32 = 6;
pub const GG_WIN_ACT_FULLSCREEN: u32 = 7;
pub const GG_WIN_ACT_MINIMIZE: u32 = 8;
pub const GG_WIN_ACT_NEXT_DISPLAY: u32 = 9;
pub const GG_WIN_ACT_CLOSE: u32 = 10;

#[repr(C)]
#[derive(Debug, Default, Clone, Copy)]
pub struct GgMacScreenshotStatus {
    pub change_count: i64,
    pub escape_seq: u64,
    pub picker_running: bool,
    pub new_image: bool,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct GgMacContextRaw {
    pub front_pid: i32,
    pub window_hash: u64,
    pub click_seq: u64,
    pub ax_trusted: u8,
    pub has_window: u8,
    pub hit_window_chrome: u8,
    pub is_finder: u8,
    pub is_desktop_surface: u8,
    pub is_terminal: u8,
    pub is_editable_input: u8,
    pub is_secure_input: u8,
    pub has_selected_text: u8,
    pub clipboard_has_files: u8,
    pub clipboard_has_text: u8,
    pub window_is_maximized: u8,
    pub multiselect_active: u8,
    pub last_click_is_touch: u8,
    pub ax_busy_timeout: u8,
    pub display_count: u32,
    pub selected_file_count: u32,
    pub last_click_x: f64,
    pub last_click_y: f64,
    pub touch_select_armed: u32,
    pub sel_bounds_valid: u32,
    pub sel_start_x: f64,
    pub sel_start_y: f64,
    pub sel_start_mid_y: f64,
    pub sel_end_x: f64,
    pub sel_end_y: f64,
    pub sel_end_mid_y: f64,
}

static EVENT_QUEUE: Mutex<VecDeque<GgMacRawEvent>> = Mutex::new(VecDeque::new());
static NEXT_WIN_ID: AtomicU64 = AtomicU64::new(1);

pub fn next_window_id() -> u64 {
    NEXT_WIN_ID.fetch_add(1, Ordering::Relaxed)
}

/// One nonactivating cursor panel per direct-touch stroke. It never receives input.
pub struct DirectCursor(*mut c_void);

impl DirectCursor {
    pub fn new() -> Self {
        Self(std::ptr::null_mut())
    }

    pub fn update(&mut self, x: &mut f64, y: &mut f64) -> bool {
        if cfg!(test) {
            return true;
        }
        unsafe { gg_macos_direct_cursor_update(&mut self.0, x, y) }
    }
}

impl Drop for DirectCursor {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { gg_macos_window_destroy(self.0) };
        }
    }
}

#[no_mangle]
pub extern "C" fn gg_rust_push_macos_event(ev: GgMacRawEvent) {
    if let Ok(mut q) = EVENT_QUEUE.lock() {
        q.push_back(ev);
    }
}

#[no_mangle]
pub extern "C" fn gg_rust_request_stop() {
    crate::request_stop();
}

#[no_mangle]
pub extern "C" fn gg_rust_is_autostart_enabled() -> bool {
    crate::autostart::query_state().is_enabled()
}

pub fn pop_event() -> Option<GgMacRawEvent> {
    EVENT_QUEUE.lock().ok()?.pop_front()
}

pub fn pingfang_path() -> Option<std::path::PathBuf> {
    use std::os::unix::ffi::OsStrExt;
    let mut buf = [0u8; libc::PATH_MAX as usize];
    // The bridge copies the file system representation into this buffer.
    let len = unsafe { gg_macos_pingfang_path(buf.as_mut_ptr(), buf.len()) };
    (len > 0).then(|| std::ffi::OsStr::from_bytes(&buf[..len]).into())
}

#[allow(dead_code)]
extern "C" {
    fn gg_macos_pingfang_path(buffer: *mut u8, capacity: usize) -> usize;
    pub fn gg_macos_init();
    pub fn gg_macos_is_dark_mode() -> bool;
    pub fn gg_macos_check_accessibility(prompt: bool) -> bool;
    pub fn gg_macos_get_screen_info(out_w: *mut u32, out_h: *mut u32, out_scale: *mut i32);
    pub fn gg_macos_wait_events(timeout_ms: i32);
    pub fn gg_macos_pump_pending_event() -> bool;

    pub fn gg_macos_window_create_with_input(
        role: u32,
        win_id: u64,
        x: i32,
        y: i32,
        w: u32,
        h: u32,
        ignores_mouse: bool,
    ) -> *mut c_void;
    pub fn gg_macos_window_set_rect(handle: *mut c_void, x: i32, y: i32, w: u32, h: u32);
    pub fn gg_macos_window_set_opacity(handle: *mut c_void, opacity: f64);
    pub fn gg_macos_window_set_ignores_mouse(handle: *mut c_void, ignores: bool);
    pub fn gg_macos_window_clear_contents(handle: *mut c_void);
    pub fn gg_macos_window_set_visible(handle: *mut c_void, visible: bool);
    pub fn gg_macos_cancel_direct_touch(handle: *mut c_void, touch_id: i32);
    pub fn gg_macos_trackpad_contact(
        handle: *mut c_void,
        x: f32,
        y: f32,
        scale: f32,
        r: u8,
        g: u8,
        b: u8,
    );
    pub fn gg_macos_window_present_rgba(
        handle: *mut c_void,
        rgba_ptr: *const u8,
        phys_w: u32,
        phys_h: u32,
        scale: i32,
    );
    pub fn gg_macos_window_destroy(handle: *mut c_void);

    pub fn gg_macos_get_external_cursor_pos(out_x: *mut f64, out_y: *mut f64) -> bool;
    pub fn gg_macos_begin_trackpad_capture(
        role: u32,
        win_id: u64,
        start_gx: f64,
        start_gy: f64,
        target_x: f64,
        target_y: f64,
    ) -> bool;
    pub fn gg_macos_end_trackpad_capture();
    pub fn gg_macos_set_mouse_associated(associated: bool);
    pub fn gg_macos_warp_cursor(x: f64, y: f64);
    fn gg_macos_direct_cursor_update(
        handle: *mut *mut c_void,
        inout_x: *mut f64,
        inout_y: *mut f64,
    ) -> bool;
    pub fn gg_macos_move_mouse(
        inout_x: *mut f64,
        inout_y: *mut f64,
        left_down: bool,
        cg_flags: u64,
    );
    pub fn gg_macos_mouse_button(
        x: f64,
        y: f64,
        btn: u32,
        pressed: bool,
        click_state: i64,
        cg_flags: u64,
    );
    pub fn gg_macos_scroll_pixel(wheel_y: i32, wheel_x: i32, cg_flags: u64);
    pub fn gg_macos_standard_function_keys() -> bool;
    pub fn gg_macos_media_key_event(key: u16, down: bool, is_repeat: bool, cg_flags: u64);
    pub fn gg_macos_key_event(
        cg_keycode: u16,
        down: bool,
        is_repeat: bool,
        is_modifier: bool,
        cg_flags: u64,
    );
    pub fn gg_macos_frontmost_is_terminal() -> bool;
    pub fn gg_macos_get_frontmost_window_center(out_x: *mut f64, out_y: *mut f64) -> bool;
    pub fn gg_macos_close_frontmost_window() -> bool;

    pub fn gg_macos_screenshot_status(previous_count: i64) -> GgMacScreenshotStatus;
    pub fn gg_macos_clipboard_snapshot() -> *mut c_void;
    pub fn gg_macos_clipboard_set_utf8(utf8_ptr: *const u8, utf8_len: usize) -> i64;
    pub fn gg_macos_clipboard_schedule_restore(
        snapshot_handle: *mut c_void,
        expected_change_count: i64,
        delay_ms: u64,
    );
    pub fn gg_macos_clipboard_free_snapshot(snapshot_handle: *mut c_void);

    pub fn gg_macos_is_secure_event_input_enabled() -> bool;
    pub fn gg_macos_query_context(
        out_raw: *mut GgMacContextRaw,
        utf8_buf: *mut u8,
        utf8_cap: usize,
    ) -> usize;
    pub fn gg_macos_window_action(action: u32) -> bool;
    pub fn gg_macos_set_finder_multiselect(enabled: bool);
    pub fn gg_macos_get_finder_multiselect() -> bool;
    pub fn gg_macos_clipboard_set_plain_utf8(utf8_ptr: *const u8, utf8_len: usize) -> bool;
    pub fn gg_macos_commit_text_utf8(utf8_ptr: *const u8, utf8_len: usize) -> bool;
    pub fn gg_macos_clipboard_get_utf8(utf8_buf: *mut u8, utf8_cap: usize) -> usize;
    pub fn gg_macos_open_accessibility_settings();
    pub fn gg_macos_post_wakeup();
    pub fn gg_macos_set_tray_update_label(utf8_ptr: *const u8, utf8_len: usize);
    pub fn gg_macos_set_tray_ball_hidden(hidden: bool);
    pub fn gg_macos_set_tray_autostart_enabled(enabled: bool);
    pub fn gg_macos_smapp_autostart_status() -> i32;
    pub fn gg_macos_smapp_set_autostart(enabled: bool) -> i32;
    pub fn gg_macos_open_mission_control();
    pub fn gg_macos_open_app_expose();
    pub fn gg_macos_show_desktop();
    pub fn gg_macos_toggle_launchpad();
    pub fn gg_macos_sync_edge_gesture_config(
        enabled: bool,
        bottom_enabled: bool,
        touch_only: bool,
        fullscreen_double_swipe: bool,
        display_scope: u32,
    );
    pub fn gg_macos_get_edge_home_screen_rect(
        display_scope: u32,
        out_x: *mut f64,
        out_y: *mut f64,
        out_w: *mut f64,
        out_h: *mut f64,
    );
    pub fn gg_macos_list_edge_screens(
        display_scope: u32,
        out_xywh4: *mut f64,
        max_screens: usize,
    ) -> usize;
    pub fn gg_macos_set_key_capture_active(active: bool);
    pub fn gg_macos_set_touch_select_armed(armed: bool);
    pub fn gg_macos_get_touch_select_armed() -> bool;
    pub fn gg_macos_clear_touch_select_range();
    pub fn gg_macos_selection_drag_begin(
        anchor_x: f64,
        anchor_y: f64,
        target_x: f64,
        target_y: f64,
        dragging_start: bool,
    );
    pub fn gg_macos_selection_drag_move(target_x: f64, target_y: f64, dragging_start: bool);
    pub fn gg_macos_selection_drag_end(target_x: f64, target_y: f64, dragging_start: bool);
}

#[derive(Default, Clone, Copy)]
pub struct PlatformConn;

impl PlatformConn {
    pub fn flush(&self) -> Result<(), ()> {
        Ok(())
    }
}

pub struct PlatformQh<T = ()>(pub std::marker::PhantomData<T>);

impl<T> PlatformQh<T> {
    pub fn new() -> Self {
        Self(std::marker::PhantomData)
    }
}

impl<T> Default for PlatformQh<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> Clone for PlatformQh<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for PlatformQh<T> {}
