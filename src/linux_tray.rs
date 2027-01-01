#[cfg(any(target_os = "linux", test))]
use std::collections::VecDeque;
#[cfg(target_os = "linux")]
use std::sync::mpsc as std_mpsc;
#[cfg(any(target_os = "linux", test))]
use std::sync::Mutex;
#[cfg(target_os = "linux")]
use std::sync::OnceLock;
#[cfg(target_os = "linux")]
use std::time::Duration;

#[cfg(any(target_os = "linux", test))]
use tiny_skia::{
    Color, FillRule, GradientStop, LinearGradient, Paint, PathBuilder, Pixmap, Point, SpreadMode,
    Stroke, Transform,
};

/// 跨平台顶栏 / 系统托盘菜单事件（由 Linux SNI 托盘与 macOS NSStatusItem 共享语义）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayEvent {
    TogglePanel,
    ToggleHideBall,
    ToggleAutostart,
    OpenSettings,
    CheckUpdate,
    ResetPos,
}

#[cfg(any(target_os = "linux", test))]
#[derive(Default)]
pub struct TrayEventQueue {
    queue: Mutex<VecDeque<TrayEvent>>,
}

#[cfg(any(target_os = "linux", test))]
impl TrayEventQueue {
    pub const fn new() -> Self {
        Self {
            queue: Mutex::new(VecDeque::new()),
        }
    }

    pub fn push(&self, ev: TrayEvent) {
        if let Ok(mut q) = self.queue.lock() {
            q.push_back(ev);
        }
    }

    pub fn pop(&self) -> Option<TrayEvent> {
        self.queue.lock().ok()?.pop_front()
    }
}

#[cfg(target_os = "linux")]
static GLOBAL_TRAY_EVENTS: TrayEventQueue = TrayEventQueue::new();

#[cfg(target_os = "linux")]
pub fn push_event(ev: TrayEvent) {
    GLOBAL_TRAY_EVENTS.push(ev);
    crate::wake_event_loop();
}

#[cfg(target_os = "linux")]
pub fn pop_event() -> Option<TrayEvent> {
    GLOBAL_TRAY_EVENTS.pop()
}

/// `com.canonical.dbusmenu` 规范中单下划线 `_` 代表助记快捷键前缀，字面量下划线需转义为 `__`
#[cfg(any(target_os = "linux", test))]
pub fn escape_dbusmenu_label(raw: &str) -> String {
    if !raw.contains('_') {
        return raw.to_string();
    }
    raw.replace('_', "__")
}

/// Linux SNI 托盘纯状态模型（方便跨平台单元测试校验文案、勾选状态与悬浮提示）
#[cfg(any(target_os = "linux", test))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinuxTrayModel {
    pub ball_hidden: bool,
    pub autostart_enabled: bool,
    pub update_label: String,
}

#[cfg(any(target_os = "linux", test))]
impl LinuxTrayModel {
    pub fn new(ball_hidden: bool, autostart_enabled: bool, update_label: String) -> Self {
        let normalized_label = if update_label.trim().is_empty() {
            "检查更新…".to_string()
        } else {
            update_label
        };
        Self {
            ball_hidden,
            autostart_enabled,
            update_label: normalized_label,
        }
    }

    pub fn hide_ball_menu_label(&self) -> &'static str {
        if self.ball_hidden {
            "显示悬浮球"
        } else {
            "隐藏悬浮球"
        }
    }

    pub fn escaped_update_menu_label(&self) -> String {
        let raw = if self.update_label.trim().is_empty() {
            "检查更新…"
        } else {
            self.update_label.as_str()
        };
        escape_dbusmenu_label(raw)
    }

    pub fn has_new_version_hint(&self) -> bool {
        self.update_label.contains("发现新版本") || self.update_label.contains("立即重启更新")
    }

    pub fn tooltip_description(&self) -> String {
        if self.ball_hidden {
            "悬浮球已隐藏（左键展开工作台，右键菜单可恢复显示）".to_string()
        } else if self.has_new_version_hint() {
            self.update_label.clone()
        } else {
            "智能情境悬浮球 · 虚拟触控板 · T9 九宫格 · Agent 操控台".to_string()
        }
    }
}

/// 多尺寸高清矢量托盘图标尺寸集（覆盖常规 16~24px 顶栏与 2x HiDPI Waybar / KDE / Swaybar）
#[cfg(any(target_os = "linux", test))]
pub const TRAY_ICON_SIZES: &[u32] = &[16, 22, 24, 32, 48];

/// StatusNotifierItem `IconPixmap` 所需的网络字节序（大端 `ARGB32`，非预乘直通 Alpha）位图
#[cfg(any(target_os = "linux", test))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayIconData {
    pub width: i32,
    pub height: i32,
    pub argb32: Vec<u8>,
}

/// 使用 `tiny-skia` 矢量直绘 GestureGear 标志性「深海曜石圆底 + 暖珀同心圆环 + 柔光圆核」顶栏图标，
/// 确保在深色与浅色 Waybar / Hyprpanel / KDE 顶栏背景下均具备清晰对比度且无抗锯齿黑边。
#[cfg(any(target_os = "linux", test))]
pub fn render_tray_icon_argb32(size: u32) -> TrayIconData {
    let s = size.max(16);
    let mut pixmap = Pixmap::new(s, s).expect("valid tray icon pixmap size");
    pixmap.fill(Color::TRANSPARENT);

    let dim = s as f32;
    let cx = dim * 0.5;
    let cy = dim * 0.5;
    let scale = dim / 24.0;

    // 1. 深海曜石圆形底盘（兼顾浅色与深色顶栏的轮廓辨识度）
    let r_bg = dim * 0.455;
    if let Some(bg_path) = PathBuilder::from_circle(cx, cy, r_bg) {
        let mut paint = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        if let Some(shader) = LinearGradient::new(
            Point::from_xy(cx, cy - r_bg),
            Point::from_xy(cx, cy + r_bg),
            vec![
                GradientStop::new(0.0, Color::from_rgba8(24, 46, 76, 246)),
                GradientStop::new(1.0, Color::from_rgba8(11, 24, 43, 250)),
            ],
            SpreadMode::Pad,
            Transform::identity(),
        ) {
            paint.shader = shader;
        } else {
            paint.set_color(Color::from_rgba8(15, 31, 54, 248));
        }
        pixmap.fill_path(
            &bg_path,
            &paint,
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }

    // 1b. 外圈微高光细边（防止在纯黑顶栏上底盘边缘融入背景）
    let rim_w = (1.0 * scale).clamp(0.85, 1.8);
    let r_rim = (r_bg - rim_w * 0.5).max(1.0);
    if let Some(rim_path) = PathBuilder::from_circle(cx, cy, r_rim) {
        let mut paint = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        paint.set_color(Color::from_rgba8(246, 220, 172, 76));
        let stroke = Stroke {
            width: rim_w,
            ..Stroke::default()
        };
        pixmap.stroke_path(&rim_path, &paint, &stroke, Transform::identity(), None);
    }

    // 2. GestureGear 标志性暖珀外环
    let r_ring = dim * 0.295;
    let ring_w = (dim * 0.084).clamp(1.35, 4.2);
    if let Some(ring_path) = PathBuilder::from_circle(cx, cy, r_ring) {
        let mut paint = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        if let Some(shader) = LinearGradient::new(
            Point::from_xy(cx, cy - r_ring),
            Point::from_xy(cx, cy + r_ring),
            vec![
                GradientStop::new(0.0, Color::from_rgba8(253, 198, 136, 255)),
                GradientStop::new(1.0, Color::from_rgba8(244, 152, 82, 255)),
            ],
            SpreadMode::Pad,
            Transform::identity(),
        ) {
            paint.shader = shader;
        } else {
            paint.set_color(Color::from_rgba8(250, 169, 104, 255));
        }
        let stroke = Stroke {
            width: ring_w,
            ..Stroke::default()
        };
        pixmap.stroke_path(&ring_path, &paint, &stroke, Transform::identity(), None);
    }

    // 3. 中心柔光实心圆核
    let r_core = (dim * 0.132).max(1.75);
    if let Some(core_path) = PathBuilder::from_circle(cx, cy, r_core) {
        let mut paint = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        paint.set_color(Color::from_rgba8(255, 241, 212, 255));
        pixmap.fill_path(
            &core_path,
            &paint,
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }

    // StatusNotifierItem IconPixmap 要求 ARGB32 网络字节序（[A, R, G, B]）直通非预乘像素
    let mut argb32 = Vec::with_capacity((s as usize) * (s as usize) * 4);
    for px in pixmap.pixels() {
        let c = px.demultiply();
        argb32.extend_from_slice(&[c.alpha(), c.red(), c.green(), c.blue()]);
    }

    TrayIconData {
        width: s as i32,
        height: s as i32,
        argb32,
    }
}

#[cfg(any(target_os = "linux", test))]
pub fn default_tray_icon_set() -> Vec<TrayIconData> {
    TRAY_ICON_SIZES
        .iter()
        .map(|&sz| render_tray_icon_argb32(sz))
        .collect()
}

// ====================== Linux StatusNotifierItem (ksni) 运行时接入 ======================

#[cfg(target_os = "linux")]
#[derive(Debug)]
enum LinuxTrayCmd {
    SetBallHidden(bool),
    SetAutostartEnabled(bool),
    SetUpdateLabel(String),
    Shutdown,
}

#[cfg(target_os = "linux")]
struct LinuxTraySenderState {
    tx: tokio::sync::mpsc::UnboundedSender<LinuxTrayCmd>,
    last_model: LinuxTrayModel,
}

#[cfg(target_os = "linux")]
static TRAY_SENDER: OnceLock<Mutex<Option<LinuxTraySenderState>>> = OnceLock::new();

#[cfg(target_os = "linux")]
fn sender_slot() -> &'static Mutex<Option<LinuxTraySenderState>> {
    TRAY_SENDER.get_or_init(|| Mutex::new(None))
}

#[cfg(target_os = "linux")]
fn cached_ksni_icons() -> Vec<ksni::Icon> {
    static ICONS: OnceLock<Vec<ksni::Icon>> = OnceLock::new();
    ICONS
        .get_or_init(|| {
            default_tray_icon_set()
                .into_iter()
                .map(|ic| ksni::Icon {
                    width: ic.width,
                    height: ic.height,
                    data: ic.argb32,
                })
                .collect()
        })
        .clone()
}

#[cfg(target_os = "linux")]
#[derive(Debug)]
struct LinuxTrayService {
    model: LinuxTrayModel,
}

#[cfg(target_os = "linux")]
impl ksni::Tray for LinuxTrayService {
    fn id(&self) -> String {
        "gesturegear".into()
    }

    fn category(&self) -> ksni::Category {
        ksni::Category::ApplicationStatus
    }

    fn title(&self) -> String {
        "GestureGear".into()
    }

    fn status(&self) -> ksni::Status {
        ksni::Status::Active
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        cached_ksni_icons()
    }

    fn tool_tip(&self) -> ksni::ToolTip {
        ksni::ToolTip {
            icon_name: String::new(),
            icon_pixmap: cached_ksni_icons(),
            title: "GestureGear".into(),
            description: self.model.tooltip_description(),
        }
    }

    fn activate(&mut self, _x: i32, _y: i32, _xdg_token: Option<String>) {
        push_event(TrayEvent::TogglePanel);
    }

    fn secondary_activate(&mut self, _x: i32, _y: i32, _xdg_token: Option<String>) {
        push_event(TrayEvent::OpenSettings);
    }

    fn menu_about_to_show(&mut self) {
        self.model.autostart_enabled = crate::autostart::query_state().is_enabled();
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::{CheckmarkItem, MenuItem, StandardItem};

        vec![
            StandardItem {
                label: "展开 / 收起工作台".into(),
                activate: Box::new(|_, _| push_event(TrayEvent::TogglePanel)),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: self.model.hide_ball_menu_label().into(),
                activate: Box::new(|_, _| push_event(TrayEvent::ToggleHideBall)),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            CheckmarkItem {
                label: "开机自动启动".into(),
                checked: self.model.autostart_enabled,
                activate: Box::new(|_, _| push_event(TrayEvent::ToggleAutostart)),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: "偏好设置…".into(),
                activate: Box::new(|_, _| push_event(TrayEvent::OpenSettings)),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: self.model.escaped_update_menu_label(),
                activate: Box::new(|_, _| push_event(TrayEvent::CheckUpdate)),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: "重置位置".into(),
                activate: Box::new(|_, _| push_event(TrayEvent::ResetPos)),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: "退出 GestureGear".into(),
                activate: Box::new(|_, _| crate::request_stop()),
                ..Default::default()
            }
            .into(),
        ]
    }
}

#[cfg(target_os = "linux")]
pub struct LinuxTrayGuard {
    done_rx: Option<std_mpsc::Receiver<()>>,
}

#[cfg(target_os = "linux")]
impl Drop for LinuxTrayGuard {
    fn drop(&mut self) {
        let maybe_tx = sender_slot()
            .lock()
            .ok()
            .and_then(|mut guard| guard.take().map(|st| st.tx));
        if let Some(tx) = maybe_tx {
            let _ = tx.send(LinuxTrayCmd::Shutdown);
            if let Some(rx) = self.done_rx.take() {
                let _ = rx.recv_timeout(Duration::from_millis(200));
            }
        }
    }
}

/// 在独立轻量后台线程启动 StatusNotifierItem + DBusMenu 服务：
/// - `assume_sni_available(true)`：即使 GestureGear 比 Waybar 先启动（如 Hyprland `exec-once` 并行拉起）
///   或中途重启 Waybar，托盘也会在宿主上线后自动完成注册/重连；
/// - `xdg_token_timeout(Duration::ZERO)`：非激活 Layer-Shell 浮层无需等待 XDG activation token，点击零延迟；
/// - 无 D-Bus 会话等极端环境自动静默降级，不阻塞 Wayland 主循环。
#[cfg(target_os = "linux")]
pub fn spawn_linux_tray(
    ball_hidden: bool,
    autostart_enabled: bool,
    update_label: String,
) -> LinuxTrayGuard {
    let initial_model = LinuxTrayModel::new(ball_hidden, autostart_enabled, update_label);
    let (cmd_tx, mut cmd_rx) = tokio::sync::mpsc::unbounded_channel::<LinuxTrayCmd>();
    let (done_tx, done_rx) = std_mpsc::channel::<()>();

    if let Ok(mut slot) = sender_slot().lock() {
        *slot = Some(LinuxTraySenderState {
            tx: cmd_tx,
            last_model: initial_model.clone(),
        });
    }

    let spawn_res = std::thread::Builder::new()
        .name("gg-linux-tray".into())
        .spawn(move || {
            let rt = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(rt) => rt,
                Err(err) => {
                    eprintln!("[gesturegear] 提示: 初始化 Linux 托盘运行时失败 ({})", err);
                    let _ = done_tx.send(());
                    return;
                }
            };

            rt.block_on(async move {
                use ksni::TrayMethods;

                let service = LinuxTrayService {
                    model: initial_model,
                };
                let handle = match service
                    .assume_sni_available(true)
                    .xdg_token_timeout(Duration::ZERO)
                    .spawn()
                    .await
                {
                    Ok(h) => h,
                    Err(err) => {
                        eprintln!("[gesturegear] 提示: Linux 系统托盘未启用 ({})", err);
                        return;
                    }
                };

                while let Some(cmd) = cmd_rx.recv().await {
                    match cmd {
                        LinuxTrayCmd::SetBallHidden(hidden) => {
                            handle
                                .update(|tray| {
                                    tray.model.ball_hidden = hidden;
                                })
                                .await;
                        }
                        LinuxTrayCmd::SetAutostartEnabled(enabled) => {
                            handle
                                .update(|tray| {
                                    tray.model.autostart_enabled = enabled;
                                })
                                .await;
                        }
                        LinuxTrayCmd::SetUpdateLabel(label) => {
                            handle
                                .update(|tray| {
                                    tray.model.update_label = if label.trim().is_empty() {
                                        "检查更新…".to_string()
                                    } else {
                                        label
                                    };
                                })
                                .await;
                        }
                        LinuxTrayCmd::Shutdown => {
                            handle.shutdown().await;
                            break;
                        }
                    }
                }
            });

            let _ = done_tx.send(());
        });

    if let Err(err) = spawn_res {
        eprintln!("[gesturegear] 提示: 无法创建 Linux 托盘后台线程 ({})", err);
        if let Ok(mut slot) = sender_slot().lock() {
            *slot = None;
        }
        return LinuxTrayGuard { done_rx: None };
    }

    LinuxTrayGuard {
        done_rx: Some(done_rx),
    }
}

#[cfg(target_os = "linux")]
pub fn set_tray_ball_hidden(hidden: bool) {
    if let Ok(mut guard) = sender_slot().lock() {
        if let Some(st) = guard.as_mut() {
            if st.last_model.ball_hidden != hidden {
                st.last_model.ball_hidden = hidden;
                let _ = st.tx.send(LinuxTrayCmd::SetBallHidden(hidden));
            }
        }
    }
}

#[cfg(target_os = "linux")]
pub fn set_tray_autostart_enabled(enabled: bool) {
    if let Ok(mut guard) = sender_slot().lock() {
        if let Some(st) = guard.as_mut() {
            if st.last_model.autostart_enabled != enabled {
                st.last_model.autostart_enabled = enabled;
                let _ = st.tx.send(LinuxTrayCmd::SetAutostartEnabled(enabled));
            }
        }
    }
}

#[cfg(target_os = "linux")]
pub fn set_tray_update_label(label: &str) {
    let normalized = if label.trim().is_empty() {
        "检查更新…"
    } else {
        label
    };
    if let Ok(mut guard) = sender_slot().lock() {
        if let Some(st) = guard.as_mut() {
            if st.last_model.update_label != normalized {
                st.last_model.update_label = normalized.to_string();
                let _ = st
                    .tx
                    .send(LinuxTrayCmd::SetUpdateLabel(normalized.to_string()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_argb_at(icon: &TrayIconData, x: u32, y: u32) -> [u8; 4] {
        let idx = ((y as usize) * (icon.width as usize) + (x as usize)) * 4;
        [
            icon.argb32[idx],
            icon.argb32[idx + 1],
            icon.argb32[idx + 2],
            icon.argb32[idx + 3],
        ]
    }

    #[test]
    fn tray_icon_argb32_renders_transparent_corners_dark_gap_amber_ring_and_bright_core() {
        let icons = default_tray_icon_set();
        assert_eq!(icons.len(), TRAY_ICON_SIZES.len());

        for (&expected_sz, icon) in TRAY_ICON_SIZES.iter().zip(icons.iter()) {
            assert_eq!(icon.width, expected_sz as i32);
            assert_eq!(icon.height, expected_sz as i32);
            assert_eq!(
                icon.argb32.len(),
                (expected_sz as usize) * (expected_sz as usize) * 4
            );

            // 四角必须在圆盘外部保持全透明
            assert_eq!(sample_argb_at(icon, 0, 0)[0], 0);
            assert_eq!(
                sample_argb_at(icon, expected_sz - 1, expected_sz - 1)[0],
                0
            );
        }

        // 在 48x48 图标上采样验证 ARGB32 网络字节序 ([A, R, G, B]) 各几何环带色彩语义
        let hi = render_tray_icon_argb32(48);
        // 1. 中心圆核 (24, 24)：高不透明度暖白亮核
        let [core_a, core_r, core_g, core_b] = sample_argb_at(&hi, 24, 24);
        assert_eq!(core_a, 255);
        assert!(core_r >= 245 && core_g >= 230 && core_b >= 200);

        // 2. 圆核与外环之间的深海曜石底盘间隙 (x = 24 + 10 = 34, y = 24)
        let [gap_a, gap_r, _gap_g, gap_b] = sample_argb_at(&hi, 34, 24);
        assert!(gap_a >= 240);
        assert!(
            gap_r < 40 && gap_b > gap_r,
            "gap between core and ring should be dark obsidian navy, got ARGB=({gap_a},{gap_r},{_gap_g},{gap_b})"
        );

        // 3. 暖珀外环中心采样点 (r_ring = 48 * 0.295 = 14.16 -> x = 24 + 14 = 38, y = 24)
        let [ring_a, ring_r, ring_g, ring_b] = sample_argb_at(&hi, 38, 24);
        assert_eq!(ring_a, 255);
        assert!(
            ring_r > 230 && ring_g > 140 && ring_r > ring_b,
            "concentric ring should be warm amber in ARGB order, got ARGB=({ring_a},{ring_r},{ring_g},{ring_b})"
        );
    }

    #[test]
    fn dbusmenu_label_escapes_underscores_without_touching_normal_text() {
        assert_eq!(escape_dbusmenu_label("检查更新…"), "检查更新…");
        assert_eq!(
            escape_dbusmenu_label("发现新版本 v0.6.1_rc1…"),
            "发现新版本 v0.6.1__rc1…"
        );
    }

    #[test]
    fn linux_tray_model_tracks_hide_ball_autostart_and_update_tooltip() {
        let mut model = LinuxTrayModel::new(false, false, String::new());
        assert_eq!(model.hide_ball_menu_label(), "隐藏悬浮球");
        assert_eq!(model.escaped_update_menu_label(), "检查更新…");
        assert!(!model.has_new_version_hint());
        assert!(model.tooltip_description().contains("智能情境悬浮球"));

        model.update_label = "发现新版本 v0.7.0_beta…".to_string();
        assert!(model.has_new_version_hint());
        assert_eq!(
            model.escaped_update_menu_label(),
            "发现新版本 v0.7.0__beta…"
        );
        assert_eq!(model.tooltip_description(), "发现新版本 v0.7.0_beta…");

        // 悬浮球隐藏提示优先级高于常规描述，便于用户从顶栏找回浮球
        model.ball_hidden = true;
        assert_eq!(model.hide_ball_menu_label(), "显示悬浮球");
        assert!(model.tooltip_description().contains("悬浮球已隐藏"));
    }

    #[test]
    fn tray_event_queue_preserves_fifo_order() {
        let q = TrayEventQueue::new();
        assert_eq!(q.pop(), None);
        q.push(TrayEvent::TogglePanel);
        q.push(TrayEvent::ToggleHideBall);
        q.push(TrayEvent::OpenSettings);
        assert_eq!(q.pop(), Some(TrayEvent::TogglePanel));
        assert_eq!(q.pop(), Some(TrayEvent::ToggleHideBall));
        assert_eq!(q.pop(), Some(TrayEvent::OpenSettings));
        assert_eq!(q.pop(), None);
    }
}
