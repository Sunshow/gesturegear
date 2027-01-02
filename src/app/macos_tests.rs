use super::*;
use crate::macos::{
    GgMacRawEvent, PlatformConn, PlatformQh, GG_DIRECT_TOUCH, GG_EV_FUNCTION_KEYS_CHANGED,
    GG_EV_KEYBOARD_BOUNDS, GG_EV_MOUSE_DOWN, GG_EV_MOUSE_DRAGGED, GG_EV_MOUSE_UP,
    GG_EV_RIGHT_MOUSE_DOWN, GG_EV_SCREEN_CHANGED, GG_EV_TOUCH_CANCEL,
};

fn fixture() -> AppState {
    let mut app = AppState::new(AppConfig::default(), false, Default::default());
    app.screen_w = 1484;
    app.screen_h = 1050;
    app.config.ball_diameter = 54;
    app.ball_win = Some(LayerWindow::create_macos_with_input(
        SurfaceRole::Ball,
        "ball",
        1254,
        598,
        68,
        68,
        false,
    ));
    app.input_engine.set_external_target(700.0, 400.0);
    app
}

fn send(app: &mut AppState, event: GgMacRawEvent) {
    app.handle_macos_event(event, &PlatformConn, &PlatformQh::new());
}

fn finger(w: &LayerWindow, x: f64, y: f64) -> GgMacRawEvent {
    finger_id(1, w, x, y)
}

fn finger_id(touch_id: i32, w: &LayerWindow, x: f64, y: f64) -> GgMacRawEvent {
    GgMacRawEvent {
        kind: GG_EV_MOUSE_DOWN,
        role: w.role as u32,
        win_id: w.win_id,
        global_x: x,
        global_y: y,
        touch_id,
        flags: GG_DIRECT_TOUCH | 1,
        ..Default::default()
    }
}

fn tap(app: &mut AppState, mut ev: GgMacRawEvent) {
    send(app, ev);
    ev.kind = GG_EV_MOUSE_UP;
    send(app, ev);
}

#[test]
fn trackpad_keyboard_button_keeps_the_same_touch_target_on_open_and_close() {
    let mut app = fixture();
    let qh = PlatformQh::new();
    app.persist = PersistentState::default();
    app.last_input_deck_mode = ModeId::Keyboard;
    let solo = PanelPlacement {
        x: 989,
        y: 708,
        scale: 1.0,
    };
    let paired = PanelPlacement {
        x: 1001,
        y: 622,
        scale: 0.85,
    };
    let keyboard = PanelPlacement {
        x: 121,
        y: 692,
        scale: 1.0,
    };
    app.persist
        .layouts
        .entry("mouse".into())
        .or_default()
        .trackpad = Some(solo);
    app.persist.layouts.insert(
        "mouse+keyboard".into(),
        SavedLayoutGeometry {
            trackpad: Some(paired),
            keyboard: Some(keyboard),
            ..Default::default()
        },
    );
    app.apply_layout("mouse", &[ModeId::Mouse], &qh);
    let tp = app.trackpad_state.as_ref().unwrap();
    let (x, y, w, h) = tp.zones.switch_agent_btn.unwrap();
    let button = finger(
        &tp.window,
        solo.x as f64 + x + w / 2.0,
        solo.y as f64 + y + h / 2.0,
    );

    // 两次点击同一屏幕坐标，第二次必须仍然命中原来的键盘按钮。
    for open in [true, false] {
        tap(&mut app, button);
        app.commit_mac_panel_positions(&qh);
        assert_eq!(app.is_panel_open(ModeId::Keyboard), open);
        let tp = app.trackpad_state.as_ref().unwrap();
        assert_eq!(tp.window.win_id, button.win_id);
        assert_eq!(
            (tp.window.pos.active_x, tp.window.pos.active_y),
            (solo.x, solo.y)
        );
        assert_eq!(tp.placement(), solo);
        if let Some(kb) = &app.keyboard_state {
            assert_eq!(
                (kb.window.pos.active_x, kb.window.pos.active_y),
                (keyboard.x, keyboard.y)
            );
        }
    }

    // 显式选择组合布局仍恢复它自己的位置和缩放。
    app.apply_layout("mouse+keyboard", &[ModeId::Mouse, ModeId::Keyboard], &qh);
    assert_eq!(app.trackpad_state.as_ref().unwrap().placement(), paired);
    let kb = app.keyboard_state.as_ref().unwrap();
    let (x, y, w, h) = kb.layout.close_btn;
    let close = finger(
        &kb.window,
        keyboard.x as f64 + x + w / 2.0,
        keyboard.y as f64 + y + h / 2.0,
    );
    tap(&mut app, close);
    assert!(!app.is_panel_open(ModeId::Keyboard));
    assert_eq!(app.trackpad_state.as_ref().unwrap().placement(), paired);
}

#[test]
fn first_open_and_deck_switches_keep_a_resized_trackpad_accessible() {
    let mut app = fixture();
    let qh = PlatformQh::new();
    app.persist = PersistentState::default();
    let pad = app.ensure_trackpad_window(
        PanelPlacement {
            x: 200,
            y: 650,
            scale: 1.15,
        },
        &qh,
    );
    app.toggle_input_deck_from_trackpad(&qh);
    for mode in [ModeId::Agent, ModeId::NineGrid, ModeId::Keyboard] {
        if mode != ModeId::Agent {
            app.switch_input_deck_mode(mode, &qh);
        }
        let tp = app.trackpad_state.as_ref().unwrap();
        assert_eq!(tp.placement(), pad);
        let deck = match mode {
            ModeId::Agent => &app.agent_state.as_ref().unwrap().window,
            ModeId::NineGrid => &app.nine_grid_state.as_ref().unwrap().window,
            ModeId::Keyboard => &app.keyboard_state.as_ref().unwrap().window,
            _ => unreachable!(),
        };
        assert!(
            deck.pos.active_x + deck.logical_w as i32 <= pad.x
                || deck.pos.active_y + deck.logical_h as i32 <= pad.y
                || deck.pos.active_x >= pad.x + tp.window.logical_w as i32
                || deck.pos.active_y >= pad.y + tp.window.logical_h as i32,
            "{mode:?} covers the trackpad"
        );
    }
    app.retile_current_layout(&qh);
    let tiled = app.compute_default_layout_geometry(&[ModeId::Mouse, ModeId::Keyboard]);
    assert_eq!(
        app.trackpad_state.as_ref().unwrap().placement(),
        tiled.trackpad.unwrap()
    );
}

#[test]
fn screen_change_forces_ball_frame_refresh_when_logical_position_is_unchanged() {
    let mut app = fixture();
    let qh = PlatformQh::new();
    let original = app
        .ball_win
        .as_ref()
        .map(|w| (w.pos.active_x, w.pos.active_y, w.pos.target_x, w.pos.target_y))
        .unwrap();

    send(
        &mut app,
        GgMacRawEvent {
            kind: GG_EV_SCREEN_CHANGED,
            width: 1920,
            height: 1200,
            scale: 2,
            ..Default::default()
        },
    );

    let ball = app.ball_win.as_ref().unwrap();
    assert_eq!(
        (ball.pos.active_x, ball.pos.active_y, ball.pos.target_x, ball.pos.target_y),
        original
    );
    assert!(
        ball.force_position_sync,
        "a screen rotation must force setFrame even when the logical ball position stays the same"
    );

    app.commit_mac_panel_positions(&qh);
    assert!(!app.ball_win.as_ref().unwrap().force_position_sync);
}

#[test]
fn direct_pad_uses_relative_motion_and_never_accepts_a_mouse_release() {
    let mut app = fixture();
    app.config.trackpad.acceleration = 0.0;
    app.config.trackpad.sensitivity = 2.0;
    app.ensure_trackpad_window(
        PanelPlacement {
            x: 900,
            y: 60,
            scale: 1.0,
        },
        &PlatformQh::new(),
    );
    let mut ev = finger(&app.trackpad_state.as_ref().unwrap().window, 1030.0, 180.0);
    send(&mut app, ev);
    assert!(app.mac_pointer_grab.is_none());
    assert!(matches!(
        app.mac_direct_touches.get(&1).map(|r| r.kind),
        Some(MacDirectTouchKind::Standard {
            role: SurfaceRole::Trackpad,
            ..
        })
    ));
    ev.kind = GG_EV_MOUSE_DRAGGED;
    ev.global_x += 12.0;
    ev.global_y -= 25.0;
    send(&mut app, ev);
    assert_eq!(app.input_engine.target_cursor, (724.0, 350.0));
    assert!(app.input_engine.pointer_moves.is_empty());
    ev.kind = GG_EV_MOUSE_UP;
    send(&mut app, GgMacRawEvent { flags: 0, touch_id: 0, ..ev });
    send(
        &mut app,
        GgMacRawEvent {
            win_id: ev.win_id + 1,
            ..ev
        },
    );
    assert!(app.mac_direct_touches.contains_key(&1));
    assert!(app.input_engine.pointer_moves.is_empty());
    ev.global_y -= 10.0;
    send(&mut app, ev);
    assert_eq!(app.input_engine.target_cursor, (724.0, 330.0));
    assert_eq!(app.input_engine.pointer_moves, [((724.0, 330.0), false)]);
    assert!(app.mac_pointer_grab.is_none() && app.mac_direct_touches.is_empty());
    assert!(app.trackpad_state.as_ref().unwrap().touches.is_empty());
}

#[test]
fn focused_input_keeps_tap_contextual_and_hold_global() {
    let mut app = fixture();
    app.config.long_press_ms = 320;
    let qh = PlatformQh::new();
    assert!(app.ingest_context_snapshot(ContextSnapshot {
        front_pid: 901,
        ax_trusted: true,
        has_window: true,
        is_editable_input: true,
        display_count: 1,
        ..Default::default()
    }));
    assert_eq!(app.context_engine.ring.as_ref().unwrap().tag, "输入");

    let ball = finger(app.ball_win.as_ref().unwrap(), 1288.0, 632.0);
    for action in ["layouts", "settings"] {
        send(&mut app, ball);
        let BallGesture::Pressed { down_at, .. } = app.ball_gesture else {
            panic!("expected a pending ball press");
        };
        app.advance_ball_long_press(down_at + Duration::from_millis(319), &qh);
        assert!(app.radial_state.is_none() && app.context_bar_state.is_none());
        app.advance_ball_long_press(down_at + Duration::from_millis(320), &qh);
        let menu = app.radial_state.as_ref().unwrap();
        assert_eq!(
            menu.items.iter().map(|i| &i.action).collect::<Vec<_>>(),
            app.config
                .radial
                .items
                .iter()
                .map(|i| &i.action)
                .collect::<Vec<_>>()
        );
        let i = menu
            .items
            .iter()
            .position(|it| it.action == action)
            .unwrap();
        let (a, b) = menu.layout.sector_angles(i);
        let angle = ((a + b) / 2.0) as f64;
        let release = GgMacRawEvent {
            kind: GG_EV_MOUSE_UP,
            global_x: ball.global_x + 90.0 * angle.cos(),
            global_y: ball.global_y + 90.0 * angle.sin(),
            ..ball
        };
        send(&mut app, release);
        match action {
            "layouts" => {
                let picker = app.radial_state.as_ref().unwrap();
                assert!(
                    picker.sticky
                        && picker
                            .items
                            .iter()
                            .all(|i| parse_layout_action(&i.action).is_some())
                );
                app.close_radial_menu();
            }
            _ => assert!(app.settings_state.is_some() && app.radial_state.is_none()),
        }
    }
    app.close_settings_window();
    send(&mut app, ball);
    send(
        &mut app,
        GgMacRawEvent {
            kind: GG_EV_MOUSE_UP,
            ..ball
        },
    );
    assert_eq!(app.context_bar_state.as_ref().unwrap().model.tag, "输入");
    assert!(app.radial_state.is_none());
}

#[test]
fn release_outside_ball_after_deadline_selects_even_without_last_drag() {
    let mut app = fixture();
    app.config.radial.items = vec![RadialItemConfig {
        label: "test".into(),
        action: "quit".into(),
    }];
    let mut ev = finger(app.ball_win.as_ref().unwrap(), 1288.0, 632.0);
    send(&mut app, ev);
    app.config.long_press_ms = 0;
    ev.kind = GG_EV_MOUSE_UP;
    ev.global_x -= 100.0;
    send(&mut app, ev);
    assert!(!app.running);
    assert!(app.radial_state.is_none());
    assert!(matches!(app.ball_gesture, BallGesture::Idle));
}

#[test]
fn cancelling_direct_slide_discards_the_sector_and_releases_the_origin() {
    let mut app = fixture();
    app.config.long_press_ms = 0;
    app.config.radial.items = vec![RadialItemConfig {
        label: "test".into(),
        action: "quit".into(),
    }];
    let mut ev = finger(app.ball_win.as_ref().unwrap(), 1288.0, 632.0);
    send(&mut app, ev);
    ev.kind = GG_EV_MOUSE_DRAGGED;
    ev.global_y -= 90.0;
    send(&mut app, ev);
    assert_eq!(app.radial_state.as_ref().unwrap().active_sector, Some(0));
    ev.kind = GG_EV_TOUCH_CANCEL;
    send(&mut app, ev);
    send(
        &mut app,
        GgMacRawEvent {
            kind: GG_EV_MOUSE_UP,
            ..ev
        },
    );
    assert!(app.running);
    assert!(app.radial_state.is_none());
    assert!(app.mac_pointer_grab.is_none() && app.mac_direct_touches.is_empty());
}

#[test]
fn lifting_in_center_clears_a_previously_highlighted_sector() {
    let mut app = fixture();
    app.config.long_press_ms = 0;
    app.config.radial.items = vec![RadialItemConfig {
        label: "test".into(),
        action: "quit".into(),
    }];
    let ev = finger(app.ball_win.as_ref().unwrap(), 1288.0, 632.0);
    send(&mut app, ev);
    send(
        &mut app,
        GgMacRawEvent {
            kind: GG_EV_MOUSE_DRAGGED,
            global_x: 1190.0,
            ..ev
        },
    );
    assert_eq!(app.radial_state.as_ref().unwrap().active_sector, Some(0));
    send(
        &mut app,
        GgMacRawEvent {
            kind: GG_EV_MOUSE_UP,
            ..ev
        },
    );
    let menu = app.radial_state.as_ref().unwrap();
    assert!(app.running && menu.sticky && menu.active_sector.is_none());
    assert!(app.mac_pointer_grab.is_none() && app.mac_direct_touches.is_empty());
}

#[test]
fn raising_overlapping_panels_keeps_the_ball_reachable_and_restores_both() {
    let mut app = fixture();
    let qh = PlatformQh::new();
    app.ensure_trackpad_window(
        PanelPlacement {
            x: 1015,
            y: 710,
            scale: 1.0,
        },
        &qh,
    );
    app.mac_pending_keyboard = MacKeyboardBounds {
        x: 0,
        y: 630,
        width: 1484,
        height: 420,
    };
    app.commit_mac_panel_positions(&qh);
    let pad = &app.trackpad_state.as_ref().unwrap().window;
    let (x, y, size) = app.current_ball_rect();
    assert!(x + size as i32 <= pad.pos.active_x || x >= pad.pos.active_x + pad.logical_w as i32);
    assert!(y + (size as i32) < 630 && pad.pos.active_y + (pad.logical_h as i32) < 630);
    assert_eq!(app.ball_win.as_ref().unwrap().pos.target_x, 1254);
    app.mac_pending_keyboard = MacKeyboardBounds::default();
    app.commit_mac_panel_positions(&qh);
    assert_eq!(app.current_ball_rect(), (1254, 598, 68));
    assert_eq!(
        app.trackpad_state.as_ref().unwrap().window.pos.active_y,
        710
    );
}

#[test]
fn keyboard_avoids_ball_ring_and_trackpad_without_changing_saved_positions() {
    let mut app = fixture();
    let qh = PlatformQh::new();
    app.ensure_trackpad_window(
        PanelPlacement {
            x: 100,
            y: 710,
            scale: 1.0,
        },
        &qh,
    );
    let ev = finger(app.ball_win.as_ref().unwrap(), 1288.0, 632.0);
    send(&mut app, ev);
    let keyboard = GgMacRawEvent {
        kind: GG_EV_KEYBOARD_BOUNDS,
        global_y: 630.0,
        width: 1484,
        height: 420,
        ..Default::default()
    };
    send(&mut app, keyboard);
    app.commit_mac_panel_positions(&qh);
    assert_eq!(app.current_ball_rect(), (1254, 598, 68));
    send(
        &mut app,
        GgMacRawEvent {
            kind: GG_EV_TOUCH_CANCEL,
            ..ev
        },
    );
    app.commit_mac_panel_positions(&qh);
    let ball = app.ball_win.as_ref().unwrap();
    assert!(ball.pos.active_y + 34 + 178 < 630);
    assert_eq!(ball.pos.target_y, 598);
    let pad = &app.trackpad_state.as_ref().unwrap().window;
    assert!(pad.pos.active_y + (pad.logical_h as i32) < 630);
    assert_eq!(pad.pos.target_y, 710);
    app.open_radial_menu(&qh, true);
    let ring = app.radial_state.as_ref().unwrap();
    assert!(ring.window.pos.active_y + (ring.window.logical_h as i32) < 630);
    send(
        &mut app,
        GgMacRawEvent {
            global_y: 30.0,
            ..keyboard
        },
    );
    app.commit_mac_panel_positions(&qh);
    assert!(app.radial_state.as_ref().unwrap().window.pos.active_y >= 450);
    send(
        &mut app,
        GgMacRawEvent {
            height: 0,
            ..keyboard
        },
    );
    app.commit_mac_panel_positions(&qh);
    assert_eq!(app.ball_win.as_ref().unwrap().pos.active_y, 598);
    assert_eq!(
        app.trackpad_state.as_ref().unwrap().window.pos.active_y,
        710
    );
}

fn shortcut_fixture() -> AppState {
    let mut app = fixture();
    app.ensure_trackpad_window(
        PanelPlacement {
            x: 900,
            y: 60,
            scale: 1.0,
        },
        &PlatformQh::new(),
    );
    app
}

fn finger_on(w: &LayerWindow, (x, y, width, height): (f64, f64, f64, f64)) -> GgMacRawEvent {
    finger(
        w,
        w.pos.active_x as f64 + x + width * 0.5,
        w.pos.active_y as f64 + y + height * 0.5,
    )
}

fn tap_control(app: &mut AppState, mut ev: GgMacRawEvent) {
    send(app, ev);
    ev.kind = GG_EV_MOUSE_UP;
    send(app, ev);
}

#[test]
fn global_transparency_previews_cancels_and_persists_on_release() {
    let mut app = shortcut_fixture();
    let qh = PlatformQh::new();
    app.config_path = std::env::temp_dir().join(format!(
        "gesturegear-test-global-transparency-{}.toml",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&app.config_path);
    app.open_settings_at_nav(&qh, SettingsNavTarget::General, true);
    let st = app.settings_state.as_ref().unwrap();
    let slider = st.layout.transparency_slider;
    let start = finger_on(&st.window, slider);
    let mut drag = start;
    drag.kind = GG_EV_MOUSE_DRAGGED;
    drag.global_x += slider.2;
    let check_preview = |app: &mut AppState, percent| {
        app.render_dirty_surfaces(&qh);
        assert_eq!(app.ball_win.as_ref().unwrap().transparency_percent, percent);
        let pad = &app.trackpad_state.as_ref().unwrap().window;
        assert_eq!(pad.transparency_percent, percent);
        let st = app.settings_state.as_ref().unwrap();
        assert_eq!(st.window.transparency_percent, percent);
        assert_eq!(st.view.global_transparency_percent, percent);
    };
    send(&mut app, start);
    check_preview(&mut app, 40);
    // 第二根手指不能接管正在拖动的滑杆或提前写入配置。
    let mut second = start;
    second.touch_id = 2;
    second.global_x -= slider.2 * 0.4;
    tap_control(&mut app, second);
    check_preview(&mut app, 40);
    send(&mut app, drag);
    check_preview(&mut app, 80);
    assert!(!app.config_path.exists());
    drag.kind = GG_EV_TOUCH_CANCEL;
    send(&mut app, drag);
    check_preview(&mut app, 0);
    assert!(!app.config_path.exists());

    // AppKit 合并中间拖动时，仍按最后一次松手位置保存。
    send(&mut app, start);
    drag.kind = GG_EV_MOUSE_UP;
    send(&mut app, drag);
    check_preview(&mut app, 80);
    let saved = |app: &AppState| -> AppConfig {
        toml::from_str(&std::fs::read_to_string(&app.config_path).unwrap()).unwrap()
    };
    assert_eq!(saved(&app).theme.global_transparency_percent, 80);
    app.close_settings_window();
    app.open_settings_at_nav(&qh, SettingsNavTarget::General, true);
    check_preview(&mut app, 80);
    let st = app.settings_state.as_ref().unwrap();
    let mut reset = finger_on(&st.window, st.layout.transparency_reset_btn);
    reset.flags = 0;
    reset.touch_id = 0;
    let mut mouse = finger_on(&st.window, st.layout.transparency_slider);
    mouse.flags = 0;
    mouse.touch_id = 0;
    tap_control(&mut app, mouse);
    check_preview(&mut app, 40);
    tap_control(&mut app, reset);
    check_preview(&mut app, 0);
    let restored = saved(&app);
    assert_eq!(restored.theme.global_transparency_percent, 0);
    assert_eq!(restored.theme.panel_alpha, AppConfig::default().theme.panel_alpha);
    std::fs::remove_file(&app.config_path).unwrap();
}

#[test]
fn floating_shortcuts_leave_the_gap_inert_and_the_title_draggable() {
    let mut app = shortcut_fixture();
    let tp = app.trackpad_state.as_ref().unwrap();
    let (x, y) = (tp.window.pos.active_x, tp.window.pos.active_y);
    let header_y = y as f64 + tp.zones.header_y;
    let gap = finger(&tp.window, x as f64 + 45.0, header_y - 2.0);
    let title = finger(&tp.window, gap.global_x, header_y + tp.zones.header_h * 0.5);
    for (mut ev, draggable) in [(gap, false), (title, true)] {
        send(&mut app, ev);
        ev.kind = GG_EV_MOUSE_DRAGGED;
        ev.global_x += 28.0;
        ev.global_y += 20.0;
        send(&mut app, ev);
        let tp = app.trackpad_state.as_ref().unwrap();
        assert_eq!(tp.header_grab.is_some(), draggable);
        let expected = if draggable { (x + 28, y + 20) } else { (x, y) };
        assert_eq!((tp.window.pos.target_x, tp.window.pos.target_y), expected);
        assert!(tp.touch_indicator.is_none());
        ev.kind = if draggable {
            GG_EV_TOUCH_CANCEL
        } else {
            GG_EV_MOUSE_UP
        };
        send(&mut app, ev);
    }
    assert!(app.input_engine.key_events.is_empty());
    assert_eq!(app.input_engine.target_cursor, (700.0, 400.0));
}

#[test]
fn trackpad_shortcuts_send_one_chord_on_release_and_cancel_outside() {
    let mut app = shortcut_fixture();
    let tp = app.trackpad_state.as_ref().unwrap();
    let events: Vec<_> = tp
        .zones
        .shortcut_buttons()
        .map(|(_, rect)| finger_on(&tp.window, rect))
        .collect();
    let enter = events[4];
    let release = GgMacRawEvent {
        kind: GG_EV_MOUSE_UP,
        ..enter
    };
    // 最后一次移动被合并到松手事件、滑出后滑回，以及系统取消。
    send(&mut app, enter);
    send(
        &mut app,
        GgMacRawEvent {
            global_x: events[3].global_x,
            ..release
        },
    );
    send(&mut app, enter);
    send(
        &mut app,
        GgMacRawEvent {
            kind: GG_EV_MOUSE_DRAGGED,
            global_y: 200.0,
            ..enter
        },
    );
    send(&mut app, release);
    send(&mut app, enter);
    send(
        &mut app,
        GgMacRawEvent {
            kind: GG_EV_TOUCH_CANCEL,
            ..enter
        },
    );
    assert!(app.input_engine.key_events.is_empty());

    // CoreGraphics 键码和修饰键掩码。鼠标与直接触摸共用同一条动作路径。
    const CMD: u64 = 0x0010_0000;
    const SHIFT: u64 = 0x0002_0000;
    const CTRL: u64 = 0x0004_0000;
    let expected = [
        (0x35, 0),
        (0x08, CMD),
        (0x09, CMD),
        (0x15, CTRL | SHIFT | CMD),
        (0x24, 0),
    ];
    assert_eq!(events.len(), expected.len());
    for (mut ev, (key, mods)) in events.into_iter().zip(expected) {
        if key == 0x08 {
            ev.flags = 0;
        }
        send(&mut app, ev);
        assert!(app.input_engine.key_events.is_empty());
        assert!(app
            .trackpad_state
            .as_ref()
            .unwrap()
            .touch_indicator
            .is_none());
        ev.kind = GG_EV_MOUSE_UP;
        send(&mut app, ev);
        let keys = std::mem::take(&mut app.input_engine.key_events);
        let mut ordinary = keys
            .iter()
            .filter(|(k, _, _)| !matches!(k, 0x37 | 0x38 | 0x3B));
        let down = ordinary.next().unwrap();
        let up = ordinary.next().unwrap();
        assert_eq!((down.0, down.1, down.2 & 0xffff_0000), (key, true, mods));
        assert_eq!((up.0, up.1), (key, false));
        assert!(ordinary.next().is_none());
        assert_eq!(keys.last().unwrap().2, 0);
    }
    assert_eq!(app.input_engine.target_cursor, (700.0, 400.0));
    assert!(!app.input_engine.left_pressed && !app.input_engine.drag_locked);
    assert!(app.trackpad_state.as_ref().unwrap().touches.is_empty());
    assert!(app.keyboard_state.is_none());
}

#[test]
fn trackpad_screenshot_stays_selected_on_release_and_esc_cancels() {
    use crate::render::ScreenshotHint;

    let mut app = shortcut_fixture();
    app.config.trackpad.shortcuts.swap(0, 3);
    app.config.trackpad.shortcuts[0].label = "框选".into();
    let tp = app.trackpad_state.as_ref().unwrap();
    let buttons: Vec<_> = tp
        .zones
        .shortcut_buttons()
        .map(|(_, rect)| finger_on(&tp.window, rect))
        .collect();
    let (shot, esc) = (buttons[0], buttons[3]);
    send(&mut app, shot);
    assert!(app.trackpad_state.as_ref().unwrap().screenshot.is_none());
    send(
        &mut app,
        GgMacRawEvent {
            kind: GG_EV_MOUSE_UP,
            global_x: esc.global_x,
            ..shot
        },
    );
    assert!(app.trackpad_state.as_ref().unwrap().screenshot.is_none());
    assert!(app.input_engine.key_events.is_empty());

    tap_control(&mut app, shot);
    let tp = app.trackpad_state.as_ref().unwrap();
    assert!(tp.touches.is_empty() && tp.window.needs_redraw);
    assert_eq!(tp.screenshot.unwrap().hint, ScreenshotHint::Selecting);
    assert!((1..=150).contains(&app.next_timeout_ms()));
    app.input_engine.key_events.clear();
    tap_control(&mut app, shot);
    assert!(app.input_engine.key_events.is_empty());
    assert!(app.trackpad_state.as_ref().unwrap().screenshot.is_some());
    tap_control(&mut app, esc);
    assert!(app.trackpad_state.as_ref().unwrap().screenshot.is_none());
    assert_eq!(
        app.input_engine.key_events,
        [(0x35, true, 0), (0x35, false, 0)]
    );

    // A deliberately configured file-saving chord keeps its original behavior.
    app.config.trackpad.shortcuts[0].action = "key:SHIFT+CMD+4".into();
    app.input_engine.key_events.clear();
    tap_control(&mut app, shot);
    assert!(app.trackpad_state.as_ref().unwrap().screenshot.is_none());
    assert!(app
        .input_engine
        .key_events
        .iter()
        .any(|&(key, down, mods)| key == 0x15 && down && mods & 0xffff_0000 == 0x0012_0000));
}

#[test]
fn trackpad_shortcut_paging_cancels_old_touches_and_survives_resize() {
    let mut app = shortcut_fixture();
    let qh = PlatformQh::new();
    app.config.trackpad.shortcuts.extend([
        ContextActionItemConfig::new("Tab", "key:TAB", "normal"),
        ContextActionItemConfig::new("退格", "key:BACKSPACE", "normal"),
    ]);
    app.refresh_trackpad_zones(&qh);
    let down = |app: &mut AppState, id, hit| {
        let pad = &app.trackpad_state.as_ref().unwrap().zones;
        let (_, (x, y, w, h)) = pad.shortcut_buttons().find(|(k, _)| *k == hit).unwrap();
        app.on_trackpad_touch_down(id, x + w * 0.5, y + h * 0.5, &PlatformConn, &qh);
    };
    down(&mut app, 1, TrackpadHit::Shortcut(0));
    down(&mut app, 2, TrackpadHit::NextShortcutPage);
    app.on_trackpad_touch_up(2, &PlatformConn, &qh);
    app.on_trackpad_touch_up(1, &PlatformConn, &qh);
    assert!(app.input_engine.key_events.is_empty());

    app.apply_trackpad_scale(0.75, false);
    down(&mut app, 3, TrackpadHit::Shortcut(5));
    app.on_trackpad_touch_up(3, &PlatformConn, &qh);
    assert_eq!(
        app.input_engine.key_events,
        [(0x30, true, 0), (0x30, false, 0)]
    );

    down(&mut app, 4, TrackpadHit::Shortcut(6));
    app.config.trackpad.shortcuts.truncate(5);
    app.refresh_trackpad_zones(&qh);
    app.on_trackpad_touch_up(4, &PlatformConn, &qh);
    assert_eq!(app.input_engine.key_events.len(), 2);
    let pad = &app.trackpad_state.as_ref().unwrap().zones;
    assert_eq!(
        pad.shortcut_buttons().next().unwrap().0,
        TrackpadHit::Shortcut(0)
    );
}

#[test]
fn trackpad_shortcut_hold_opens_the_editor_before_release_without_sending_keys() {
    let mut app = shortcut_fixture();
    let qh = PlatformQh::new();
    app.config.long_press_ms = 480;
    let tp = app.trackpad_state.as_ref().unwrap();
    let shot = finger_on(&tp.window, tp.zones.shortcut_buttons().nth(3).unwrap().1);
    send(&mut app, shot);
    let (id, deadline) = app.next_shortcut_hold().unwrap();
    let down = app.trackpad_state.as_ref().unwrap().touches[&id].down_at;
    assert_eq!(deadline - down, Duration::from_millis(480));
    assert!((1..=480).contains(&app.next_timeout_ms()));
    app.advance_shortcut_hold(deadline - Duration::from_millis(1), &qh);
    assert!(app.settings_state.is_none());
    app.advance_shortcut_hold(deadline, &qh);
    let st = app.settings_state.as_ref().unwrap();
    assert_eq!(st.view.nav, SettingsNavTarget::TrackpadShortcuts);
    assert_eq!(st.view.right_tab, SettingsRightTab::Editor);
    assert_eq!(st.view.selected_item_idx, 3);
    assert!(app.next_shortcut_hold().is_none());
    // Even closing the settings before lifting the finger cannot fire the shortcut.
    app.close_settings_window();
    send(
        &mut app,
        GgMacRawEvent {
            kind: GG_EV_MOUSE_UP,
            ..shot
        },
    );
    assert!(app.settings_state.is_none());
    assert!(app.input_engine.key_events.is_empty());
    tap_control(&mut app, shot);
    assert!(!app.input_engine.key_events.is_empty());
}

#[test]
fn trackpad_shortcut_right_click_selects_the_paged_item_and_reuses_settings() {
    let mut app = shortcut_fixture();
    let qh = PlatformQh::new();
    app.config
        .trackpad
        .shortcuts
        .resize(10, ContextActionItemConfig::new("Tab", "key:TAB", "normal"));
    app.refresh_trackpad_zones(&qh);
    app.apply_trackpad_scale(0.75, false);
    let tp = app.trackpad_state.as_mut().unwrap();
    tp.zones.next_shortcut_page();
    let (_, key) = tp
        .zones
        .shortcut_buttons()
        .find(|(hit, _)| *hit == TrackpadHit::Shortcut(9))
        .unwrap();
    let right = |rect| GgMacRawEvent {
        kind: GG_EV_RIGHT_MOUSE_DOWN,
        flags: 0,
        ..finger_on(&tp.window, rect)
    };
    let button = right(key);
    let pager = right(tp.zones.shortcut_buttons().last().unwrap().1);
    let outside = [
        right(tp.zones.pad_rect),
        right(tp.zones.settings_btn),
        right((1.0, 0.0, 1.0, 1.0)),
        right((50.0, tp.zones.header_y - 2.0, 1.0, 1.0)),
        GgMacRawEvent {
            win_id: button.win_id + 1,
            ..button
        },
    ];
    for ev in outside {
        send(&mut app, ev);
        assert!(app.settings_state.is_none());
    }
    app.open_settings_at_nav(&qh, SettingsNavTarget::General, true);
    let settings_id = app.settings_state.as_ref().unwrap().window.win_id;
    send(&mut app, button);
    let st = app.settings_state.as_ref().unwrap();
    assert_eq!(st.window.win_id, settings_id);
    assert_eq!(st.view.nav, SettingsNavTarget::TrackpadShortcuts);
    assert_eq!(st.view.right_tab, SettingsRightTab::Editor);
    assert_eq!(st.view.selected_item_idx, 9);
    assert!(st.layout.active_slots.iter().any(|slot| slot.item_idx == 9));
    send(&mut app, pager);
    assert_eq!(
        app.settings_state.as_ref().unwrap().view.right_tab,
        SettingsRightTab::Library
    );
    let tp = app.trackpad_state.as_ref().unwrap();
    assert_eq!(
        tp.zones.shortcut_buttons().next().unwrap().0,
        TrackpadHit::Shortcut(5)
    );
    assert!(app.input_engine.key_events.is_empty());
}

#[test]
fn trackpad_shortcut_hold_cancels_on_motion_and_handles_a_delayed_release() {
    let mut app = shortcut_fixture();
    let qh = PlatformQh::new();
    let tp = app.trackpad_state.as_ref().unwrap();
    let (_, rect) = tp.zones.shortcut_buttons().last().unwrap();
    let mut enter = finger_on(&tp.window, rect);
    let mut gap = finger_on(&tp.window, (rect.0 - 4.0, rect.1, 2.0, rect.3));
    for offset in [18.0, -rect.2] {
        send(&mut app, enter);
        send(
            &mut app,
            GgMacRawEvent {
                kind: GG_EV_MOUSE_DRAGGED,
                global_x: enter.global_x + offset,
                ..enter
            },
        );
        app.advance_shortcut_hold(Instant::now() + Duration::from_secs(1), &qh);
        send(
            &mut app,
            GgMacRawEvent {
                kind: GG_EV_MOUSE_UP,
                ..enter
            },
        );
    }
    send(&mut app, enter);
    send(
        &mut app,
        GgMacRawEvent {
            kind: GG_EV_TOUCH_CANCEL,
            ..enter
        },
    );
    assert!(app.next_shortcut_hold().is_none());
    tap_control(&mut app, gap);
    assert!(app.settings_state.is_none());
    send(&mut app, gap);
    app.advance_shortcut_hold(Instant::now() + Duration::from_secs(1), &qh);
    gap.kind = GG_EV_MOUSE_UP;
    send(&mut app, gap);
    assert_eq!(
        app.settings_state.as_ref().unwrap().view.right_tab,
        SettingsRightTab::Library
    );
    app.close_settings_window();
    // A mouse release can be delivered before the next timer tick.
    enter.flags = 0;
    send(&mut app, enter);
    let (id, _) = app.next_shortcut_hold().unwrap();
    app.trackpad_state
        .as_mut()
        .unwrap()
        .touches
        .get_mut(&id)
        .unwrap()
        .down_at -= Duration::from_secs(1);
    send(
        &mut app,
        GgMacRawEvent {
            kind: GG_EV_MOUSE_UP,
            ..enter
        },
    );
    assert_eq!(
        app.settings_state.as_ref().unwrap().view.selected_item_idx,
        4
    );
    assert!(app.input_engine.key_events.is_empty());
}

#[test]
fn trackpad_shortcut_editor_reorders_edits_hides_and_restores_live() {
    let mut app = shortcut_fixture();
    let qh = PlatformQh::new();
    app.config_path = std::env::temp_dir().join(format!(
        "gesturegear-test-trackpad-shortcuts-{}.toml",
        std::process::id()
    ));
    let tap = |app: &mut AppState, rect: fn(&SettingsUiLayout) -> (f64, f64, f64, f64)| {
        let st = app.settings_state.as_ref().unwrap();
        let ev = finger_on(&st.window, rect(&st.layout));
        tap_control(app, ev);
    };
    let tp = app.trackpad_state.as_ref().unwrap();
    let original_h = tp.window.logical_h;
    let gear = finger_on(&tp.window, tp.zones.settings_btn);
    tap_control(&mut app, gear);
    assert_eq!(
        app.settings_state.as_ref().unwrap().view.nav,
        SettingsNavTarget::EdgeGestures
    );
    tap(&mut app, |l| l.tp_shortcuts_btn);
    assert_eq!(
        app.settings_state.as_ref().unwrap().view.nav,
        SettingsNavTarget::TrackpadShortcuts
    );
    let defaults = app.config.trackpad.shortcuts.clone();
    tap(&mut app, |l| l.active_slots[0].down_rect);
    assert_eq!(app.config.trackpad.shortcuts[0].action, "copy");
    tap(&mut app, |l| l.active_slots[1].remove_rect);
    assert_eq!(app.config.trackpad.shortcuts.len(), 4);
    tap(&mut app, |l| l.lib_rows[5].1);
    assert_eq!(app.config.trackpad.shortcuts[4].action, "undo");
    tap(&mut app, |l| l.active_slots[4].row_rect);
    tap(&mut app, |l| l.item_label_field);
    tap(&mut app, |l| l.editor_clear_btn);
    app.apply_settings_text_op(TextOp::Push("返回".into()), &qh);
    tap(&mut app, |l| l.item_action_field);
    tap(&mut app, |l| l.editor_clear_btn);
    app.apply_settings_text_op(TextOp::Push("key:ESC".into()), &qh);
    tap(&mut app, |l| l.editor_finish_btn);
    tap(&mut app, |l| l.style_btns[3]);
    assert_eq!(
        app.config.trackpad.shortcuts[4],
        ContextActionItemConfig::new("返回", "key:ESC", "success")
    );
    tap(&mut app, |l| l.scene_enable_btn);
    let hidden = app.trackpad_state.as_ref().unwrap();
    assert!(hidden.window.logical_h < original_h);
    assert_eq!(
        hidden.window.pos.target_y + hidden.window.logical_h as i32,
        60 + original_h as i32
    );
    assert_eq!(hidden.zones.shortcut_buttons().count(), 0);
    let saved: AppConfig =
        toml::from_str(&std::fs::read_to_string(&app.config_path).unwrap()).unwrap();
    assert!(!saved.trackpad.show_shortcut_bar);
    assert_eq!(saved.trackpad.shortcuts, app.config.trackpad.shortcuts);
    tap(&mut app, |l| l.scene_enable_btn);
    let tp = app.trackpad_state.as_ref().unwrap();
    assert_eq!(tp.window.logical_h, original_h);
    let (_, rect) = tp.zones.shortcut_buttons().last().unwrap();
    let key = finger_on(&tp.window, rect);
    tap_control(&mut app, key);
    assert_eq!(
        app.input_engine.key_events,
        [(0x35, true, 0), (0x35, false, 0)]
    );
    tap(&mut app, |l| l.add_custom_item_btn);
    assert!(app.is_settings_editing());
    tap(&mut app, |l| l.template_btns[5]);
    assert!(!app.is_settings_editing());
    assert_eq!(app.config.trackpad.shortcuts[5].label, "Tab");
    assert_eq!(app.config.trackpad.shortcuts[5].action, "key:TAB");
    tap(&mut app, |l| l.scene_reset_or_del_btn);
    assert_eq!(app.config.trackpad.shortcuts, defaults);
    tap(&mut app, |l| l.tp_shortcuts_btn);
    assert_eq!(
        app.settings_state.as_ref().unwrap().view.nav,
        SettingsNavTarget::EdgeGestures
    );
    std::fs::remove_file(&app.config_path).unwrap();
}

#[test]
fn settings_edge_page_toggles_trackpad_voice_pill_live_and_persists_config() {
    let mut app = fixture();
    let qh = PlatformQh::new();
    let tmp_cfg = std::env::temp_dir().join(format!(
        "gesturegear-test-trackpad-voice-{}.toml",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&tmp_cfg);
    app.config_path = tmp_cfg.clone();

    app.ensure_trackpad_window(
        PanelPlacement {
            x: 900,
            y: 60,
            scale: 1.0,
        },
        &qh,
    );
    assert!(
        app.trackpad_state
            .as_ref()
            .unwrap()
            .zones
            .voice_btn
            .is_some(),
        "trackpad voice pill should be visible by default"
    );

    app.open_settings_at_nav(&qh, SettingsNavTarget::EdgeGestures, true);
    let (st_win_x, st_win_y, voice_rect) = {
        let st = app.settings_state.as_ref().unwrap();
        assert!(st.view.trackpad.show_voice_button);
        (
            st.window.pos.active_x as f64,
            st.window.pos.active_y as f64,
            st.layout.tp_voice_btn,
        )
    };

    // 点击「触控与小白条」首行的「🎤 语音键」开关 -> 实时隐藏已展开触控板顶栏的语音胶囊并写入配置文件
    let click_x = st_win_x + voice_rect.0 + voice_rect.2 * 0.5;
    let click_y = st_win_y + voice_rect.1 + voice_rect.3 * 0.5;
    let mut ev = finger(&app.settings_state.as_ref().unwrap().window, click_x, click_y);
    send(&mut app, ev);
    ev.kind = GG_EV_MOUSE_UP;
    send(&mut app, ev);

    assert!(!app.config.trackpad.show_voice_button);
    assert!(!app.settings_state.as_ref().unwrap().view.trackpad.show_voice_button);
    assert!(
        app.trackpad_state
            .as_ref()
            .unwrap()
            .zones
            .voice_btn
            .is_none(),
        "disabling voice button in settings must immediately remove trackpad voice pill"
    );

    let persisted_raw = std::fs::read_to_string(&tmp_cfg).expect("temp config written");
    let persisted_cfg: AppConfig = toml::from_str(&persisted_raw).expect("valid saved toml");
    assert!(!persisted_cfg.trackpad.show_voice_button);

    // 再次点击开关 -> 实时恢复顶栏语音胶囊
    let mut ev2 = finger(&app.settings_state.as_ref().unwrap().window, click_x, click_y);
    send(&mut app, ev2);
    ev2.kind = GG_EV_MOUSE_UP;
    send(&mut app, ev2);

    assert!(app.config.trackpad.show_voice_button);
    assert!(app.settings_state.as_ref().unwrap().view.trackpad.show_voice_button);
    assert!(
        app.trackpad_state
            .as_ref()
            .unwrap()
            .zones
            .voice_btn
            .is_some()
    );

    let _ = std::fs::remove_file(&tmp_cfg);
}

#[test]
fn secure_input_auto_switches_nine_grid_and_trackpad_combo_preserves_last_layout_and_survives_ax_timeout() {
    let mut app = fixture();
    let qh = PlatformQh::new();
    app.persist = PersistentState::default();

    // 1. 单开 T9 九宫格并带有未上屏拼音缓冲 -> 聚焦密码框：清空缓冲（不上屏）并无缝切换为 87 键全键盘
    app.apply_layout("nine_grid", &[ModeId::NineGrid], &qh);
    assert_eq!(app.open_panels(), vec![ModeId::NineGrid]);
    assert_eq!(app.persist.last_layout.as_deref(), Some("nine_grid"));
    assert_eq!(app.persist.last_panels, vec![ModeId::NineGrid]);
    assert_eq!(app.last_input_deck_mode, ModeId::NineGrid);

    let now = Instant::now();
    app.ensure_t9_engine().on_digit_key(6, now);
    app.ensure_t9_engine().on_digit_key(4, now);
    assert!(app.ensure_t9_engine().is_composing());

    let secure_snap = ContextSnapshot {
        front_pid: 777,
        window_hash: 0x4411,
        click_seq: 1,
        ax_trusted: true,
        bundle_id: "com.google.Chrome".into(),
        app_name: "Google Chrome".into(),
        has_window: true,
        is_editable_input: true,
        is_secure_input: true,
        display_count: 1,
        ..ContextSnapshot::default()
    };
    assert!(app.ingest_context_snapshot(secure_snap.clone()));
    assert!(!app.ensure_t9_engine().is_composing());
    assert!(
        app.input_engine.test_committed_texts.is_empty(),
        "uncommitted T9 pinyin must be discarded without pasting on password focus"
    );
    assert_eq!(app.open_panels(), vec![ModeId::Keyboard]);
    assert!(app.secure_auto_switched_from_nine_grid);
    // 持久化的 last_layout / last_panels / last_input_deck_mode 不被临时密码切换污染
    assert_eq!(app.persist.last_layout.as_deref(), Some("nine_grid"));
    assert_eq!(app.persist.last_panels, vec![ModeId::NineGrid]);
    assert_eq!(app.last_input_deck_mode, ModeId::NineGrid);

    let ring = app.context_engine.ring.as_ref().expect("secure ring");
    assert_eq!(ring.tag, "密码");
    assert_eq!(ring.tint, ContextThemeTint::UndoShield);
    assert_eq!(
        ring.items
            .iter()
            .find(|i| i.action == "ctx:toggle_keyboard")
            .map(|i| i.style),
        Some(crate::context::CapsuleActionStyle::ActiveToggle)
    );

    // 2. 密码框停留期间发生瞬时 ax_busy_timeout：保持 87 键全键盘与 🔒 密码稳态，绝不来回抖动跳切
    let busy_snap = ContextSnapshot {
        front_pid: 777,
        window_hash: 0x4411,
        click_seq: 1,
        ax_trusted: true,
        bundle_id: "com.google.Chrome".into(),
        app_name: "Google Chrome".into(),
        has_window: true,
        is_editable_input: false,
        is_secure_input: false,
        ax_busy_timeout: true,
        display_count: 1,
        ..ContextSnapshot::default()
    };
    assert!(!app.ingest_context_snapshot(busy_snap.clone()));
    assert!(!app.ingest_context_snapshot(busy_snap));
    assert_eq!(app.open_panels(), vec![ModeId::Keyboard]);
    assert!(app.secure_auto_switched_from_nine_grid);
    assert_eq!(
        app.context_engine.ring.as_ref().map(|r| r.tag.as_str()),
        Some("密码")
    );

    // 3. 焦点离开密码框 -> 自动无缝恢复为 T9 九宫格并重置标志
    let normal_snap = ContextSnapshot {
        is_secure_input: false,
        click_seq: 2,
        ..secure_snap.clone()
    };
    assert!(app.ingest_context_snapshot(normal_snap.clone()));
    assert_eq!(app.open_panels(), vec![ModeId::NineGrid]);
    assert!(!app.secure_auto_switched_from_nine_grid);
    assert_eq!(app.persist.last_layout.as_deref(), Some("nine_grid"));

    // 4. 同屏组合 `Mouse + NineGrid` -> `Mouse + Keyboard` -> `Mouse + NineGrid`（保持触控板原位且不污染 last_layout）
    app.apply_layout("mouse+nine_grid", &[ModeId::Mouse, ModeId::NineGrid], &qh);
    assert_eq!(app.open_panels(), vec![ModeId::Mouse, ModeId::NineGrid]);
    assert_eq!(app.persist.last_layout.as_deref(), Some("mouse+nine_grid"));
    let pad_before = app.trackpad_state.as_ref().unwrap().placement();

    assert!(app.ingest_context_snapshot(secure_snap.clone()));
    assert_eq!(app.open_panels(), vec![ModeId::Mouse, ModeId::Keyboard]);
    assert!(app.secure_auto_switched_from_nine_grid);
    assert_eq!(app.trackpad_state.as_ref().unwrap().placement(), pad_before);
    assert_eq!(app.persist.last_layout.as_deref(), Some("mouse+nine_grid"));

    assert!(app.ingest_context_snapshot(normal_snap.clone()));
    assert_eq!(app.open_panels(), vec![ModeId::Mouse, ModeId::NineGrid]);
    assert!(!app.secure_auto_switched_from_nine_grid);
    assert_eq!(app.trackpad_state.as_ref().unwrap().placement(), pad_before);
    assert_eq!(app.persist.last_layout.as_deref(), Some("mouse+nine_grid"));

    // 5. 用户在密码框期间主动手动关掉 87 键键盘或手动切换形态 -> 清除标志，失焦后不再乱跳
    app.apply_layout("nine_grid", &[ModeId::NineGrid], &qh);
    assert!(app.ingest_context_snapshot(secure_snap.clone()));
    assert_eq!(app.open_panels(), vec![ModeId::Keyboard]);
    app.close_single_panel(ModeId::Keyboard, &qh);
    assert!(!app.secure_auto_switched_from_nine_grid);
    assert!(app.open_panels().is_empty());
    assert_eq!(app.persist.last_layout.as_deref(), Some("nine_grid"));
    assert!(app.ingest_context_snapshot(normal_snap.clone()));
    assert!(
        app.open_panels().is_empty(),
        "leaving password box after manual close must not reopen NineGrid"
    );

    app.apply_layout("nine_grid", &[ModeId::NineGrid], &qh);
    assert!(app.ingest_context_snapshot(secure_snap.clone()));
    assert_eq!(app.open_panels(), vec![ModeId::Keyboard]);
    app.switch_input_deck_mode(ModeId::Agent, &qh);
    assert!(!app.secure_auto_switched_from_nine_grid);
    assert_eq!(app.open_panels(), vec![ModeId::Agent]);
    assert!(app.ingest_context_snapshot(normal_snap));
    assert_eq!(
        app.open_panels(),
        vec![ModeId::Agent],
        "leaving password box after manual switch to Agent must keep Agent"
    );

    // 6. GestureGear 自身设置中心内部文本编辑不受外部 is_secure_input 抢断，退出编辑后若外部仍处于安全态再平滑切换
    app.apply_layout("nine_grid", &[ModeId::NineGrid], &qh);
    app.open_settings_at_nav(&qh, SettingsNavTarget::GlobalRing, true);
    app.start_settings_field_edit(
        SettingsEditField::ItemLabel,
        Some("初始".into()),
        &PlatformConn,
        &qh,
    );
    assert!(app.is_settings_editing());
    assert!(app.ingest_context_snapshot(secure_snap));
    assert_eq!(
        app.open_panels(),
        vec![ModeId::NineGrid],
        "internal settings editing must keep NineGrid active even if background secure input is set"
    );
    app.dispatch_t9_output(T9Output::CommitText("标签".into()), &PlatformConn, &qh);
    assert_eq!(
        app.settings_state
            .as_ref()
            .and_then(|st| st.view.editing.as_ref().map(|(_, s)| s.as_str())),
        Some("初始标签")
    );
    assert!(app.input_engine.test_committed_texts.is_empty());

    app.finish_settings_text_edit();
    assert!(!app.is_settings_editing());
    assert_eq!(
        app.open_panels(),
        vec![ModeId::Keyboard],
        "finishing internal settings edit while external secure input remains active should switch to 87-key Keyboard"
    );
    assert!(app.secure_auto_switched_from_nine_grid);
}

#[test]
fn secure_input_releases_active_voice_blocks_agent_text_injection_and_blocks_clipboard_and_user_dict() {
    let mut app = fixture();
    let conn = PlatformConn;
    let qh = PlatformQh::new();

    let normal_term = ContextSnapshot {
        front_pid: 815,
        window_hash: 0x9100,
        click_seq: 1,
        ax_trusted: true,
        bundle_id: "com.mitchellh.ghostty".into(),
        app_name: "Ghostty".into(),
        has_window: true,
        is_terminal: true,
        is_secure_input: false,
        display_count: 1,
        ..ContextSnapshot::default()
    };
    let sudo_term = ContextSnapshot {
        is_secure_input: true,
        click_seq: 2,
        ..normal_term.clone()
    };

    // 1. Hold 语音模式：按住触控板语音胶囊录音中 -> 进入 sudo 安全态立即自动释放语音按键，且安全态下拒绝触发语音
    app.apply_layout("mouse+agent", &[ModeId::Mouse, ModeId::Agent], &qh);
    assert!(app.ingest_context_snapshot(normal_term.clone()));
    let (tp_win, tp_vx, tp_vy) = {
        let tp = app.trackpad_state.as_ref().unwrap();
        let vr = tp.zones.voice_btn.expect("trackpad voice btn");
        (
            tp.window.win_id,
            tp.window.pos.active_x as f64 + vr.0 + vr.2 * 0.5,
            tp.window.pos.active_y as f64 + vr.1 + vr.3 * 0.5,
        )
    };
    send(
        &mut app,
        GgMacRawEvent {
            kind: GG_EV_MOUSE_DOWN,
            role: SurfaceRole::Trackpad as u32,
            win_id: tp_win,
            global_x: tp_vx,
            global_y: tp_vy,
            flags: GG_DIRECT_TOUCH | 1,
            ..Default::default()
        },
    );
    assert!(app.input_engine.is_holding_chord());
    assert!(app.trackpad_state.as_ref().unwrap().voice_touch_id.is_some());

    // 进入终端 sudo 安全态 -> 立即释放按住的语音键
    assert!(app.ingest_context_snapshot(sudo_term.clone()));
    assert!(!app.input_engine.is_holding_chord());
    assert!(app.trackpad_state.as_ref().unwrap().voice_touch_id.is_none());
    // 清理上一轮手指抓持后在安全态下再次尝试触发语音 -> 严禁触发
    send(
        &mut app,
        GgMacRawEvent {
            kind: GG_EV_TOUCH_CANCEL,
            role: SurfaceRole::Trackpad as u32,
            win_id: tp_win,
            flags: GG_DIRECT_TOUCH | 1,
            ..Default::default()
        },
    );
    assert!(!app.trigger_voice_down(&conn, &qh));
    assert!(!app.input_engine.is_holding_chord());

    // 2. Tap 语音模式：点按开启持续录音态 -> 进入 sudo 安全态立即发送停止并退出录音高亮
    assert!(app.ingest_context_snapshot(normal_term.clone()));
    app.config.agent.voice_mode = "tap".into();
    app.input_engine.test_key_chords.clear();
    let _ = app.trigger_voice_down(&conn, &qh);
    assert!(app.voice_tap_recording);
    assert_eq!(app.input_engine.test_key_chords.len(), 1);

    assert!(app.ingest_context_snapshot(sudo_term.clone()));
    assert!(!app.voice_tap_recording);
    assert!(!app.context_engine.voice_recording_active);
    assert_eq!(
        app.input_engine.test_key_chords.len(),
        2,
        "entering secure input during tap-to-talk must emit stop key tap"
    );
    assert!(!app.trigger_voice_down(&conn, &qh));
    assert!(!app.voice_tap_recording);
    assert_eq!(app.input_engine.test_key_chords.len(), 2);

    // 3. Agent 操控台卡片点击：安全态下严禁执行 submit: / draft: 文本注入，但保留普通控制键（如 Ctrl+C / Enter）
    app.config.agent.profiles[0].zones[0].items[0].action = "submit:claude --dangerously-skip".into();
    app.config.agent.profiles[0].zones[0].items[1].action = "draft:long prompt text".into();
    app.refresh_agent_layout();
    app.input_engine.test_injected_texts.clear();

    let (ag_win, c0_pt, c1_pt) = {
        let ag = app.agent_state.as_ref().unwrap();
        let left_n = app.config.agent.profiles[0].left_zone.items.len();
        let r0 = ag.layout.cards[left_n].rect;
        let r1 = ag.layout.cards[left_n + 1].rect;
        let ox = ag.window.pos.active_x as f64;
        let oy = ag.window.pos.active_y as f64;
        (
            ag.window.win_id,
            (ox + r0.0 + r0.2 * 0.5, oy + r0.1 + r0.3 * 0.5),
            (ox + r1.0 + r1.2 * 0.5, oy + r1.1 + r1.3 * 0.5),
        )
    };
    for (gx, gy) in [c0_pt, c1_pt] {
        tap(
            &mut app,
            GgMacRawEvent {
                kind: GG_EV_MOUSE_DOWN,
                role: SurfaceRole::Agent as u32,
                win_id: ag_win,
                global_x: gx,
                global_y: gy,
                flags: GG_DIRECT_TOUCH | 1,
                ..Default::default()
            },
        );
    }
    assert!(
        app.input_engine.test_injected_texts.is_empty(),
        "Agent submit: and draft: cards must be blocked while terminal sudo secure input is active"
    );

    // 4. 外部安全态下严禁 T9 文本写剪贴板（gg_macos_commit_text_utf8）且严禁写入 t9_user.tsv
    let tmp_tsv = std::env::temp_dir().join(format!(
        "gesturegear-test-app-t9-secure-{}.tsv",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&tmp_tsv);
    {
        let eng = app.ensure_t9_engine();
        eng.user_dict = crate::t9_engine::UserT9Dict::new_in_memory();
        assert!(eng.suppress_user_dict_learning);
        let t0 = Instant::now();
        for d in [6, 4, 4, 2, 6] {
            eng.on_digit_key(d, t0);
        }
        let out = eng.commit_candidate(0);
        assert_eq!(eng.user_dict.boost_for_word("你好"), 0);
        app.dispatch_t9_output(out, &conn, &qh);
    }
    assert!(
        app.input_engine.test_committed_texts.is_empty(),
        "external T9 text commit via pasteboard must be blocked in secure input"
    );
    assert!(!tmp_tsv.exists());

    // 5. 退出 sudo 安全态后，点击同一张 Agent submit: 卡片恢复正常注入
    assert!(app.ingest_context_snapshot(normal_term));
    tap(
        &mut app,
        GgMacRawEvent {
            kind: GG_EV_MOUSE_DOWN,
            role: SurfaceRole::Agent as u32,
            win_id: ag_win,
            global_x: c0_pt.0,
            global_y: c0_pt.1,
            flags: GG_DIRECT_TOUCH | 1,
            ..Default::default()
        },
    );
    assert_eq!(
        app.input_engine.test_injected_texts,
        vec![("claude --dangerously-skip".into(), true)]
    );
}

fn finger_id_on(
    touch_id: i32,
    w: &LayerWindow,
    (x, y, width, height): (f64, f64, f64, f64),
) -> GgMacRawEvent {
    finger_id(
        touch_id,
        w,
        w.pos.active_x as f64 + x + width * 0.5,
        w.pos.active_y as f64 + y + height * 0.5,
    )
}

fn keyboard_finger(kb: &KeyboardState, id: i32, keycode: u32) -> GgMacRawEvent {
    let idx = KEYS_87
        .iter()
        .position(|k| k.keycode == keycode)
        .expect("matching 87-key spec must exist");
    finger_id_on(id, &kb.window, kb.layout.key_rects[idx])
}

fn set_standard_function_keys(app: &mut AppState, enabled: bool) {
    send(app, GgMacRawEvent {
        kind: GG_EV_FUNCTION_KEYS_CHANGED,
        flags: u8::from(enabled),
        ..Default::default()
    });
}

#[test]
fn keyboard_taps_and_chords_preserve_mac_modifier_keycodes_and_device_flags() {
    use crate::input::{
        KEY_A, KEY_FN, KEY_LEFTALT, KEY_LEFTCTRL, KEY_LEFTMETA, KEY_LEFTSHIFT, KEY_RIGHTALT,
        KEY_RIGHTCTRL, KEY_RIGHTMETA, KEY_RIGHTSHIFT,
    };

    let mut app = fixture();
    app.apply_layout("keyboard", &[ModeId::Keyboard], &PlatformQh::new());
    // CGKeyCode 与 IOLLEvent.h 的通用标志和设备侧标志，含右 Control 的非连续位。
    for (keycode, cg, flags) in [
        (KEY_LEFTSHIFT, 0x38, 0x0002_0002),
        (KEY_RIGHTSHIFT, 0x3c, 0x0002_0004),
        (KEY_LEFTMETA, 0x37, 0x0010_0008),
        (KEY_RIGHTMETA, 0x36, 0x0010_0010),
        (KEY_LEFTALT, 0x3a, 0x0008_0020),
        (KEY_RIGHTALT, 0x3d, 0x0008_0040),
        (KEY_LEFTCTRL, 0x3b, 0x0004_0001),
        (KEY_RIGHTCTRL, 0x3e, 0x0004_2000),
        (KEY_FN, 0x3f, 0x0080_0000),
    ] {
        let kb = app.keyboard_state.as_ref().unwrap();
        let modifier = keyboard_finger(kb, 1, keycode);
        let a = keyboard_finger(kb, 2, KEY_A);
        let expected = [
            (cg, true, flags),
            (0x00, true, flags),
            (0x00, false, flags),
            (cg, false, 0),
        ];

        send(&mut app, modifier);
        tap(&mut app, a);
        send(&mut app, GgMacRawEvent { kind: GG_EV_MOUSE_UP, ..modifier });
        assert_eq!(std::mem::take(&mut app.input_engine.key_events), expected);

        // 单击释放后，下一键应重新按下原先的那一侧。
        tap(&mut app, modifier);
        if keycode == KEY_FN {
            // 单独点按 fn 只切换键层，不触发系统的地球键快捷操作。
            assert!(app.input_engine.key_events.is_empty());
        } else {
            assert_eq!(
                std::mem::take(&mut app.input_engine.key_events),
                [(cg, true, flags), (cg, false, 0)]
            );
        }
        tap(&mut app, a);
        assert_eq!(std::mem::take(&mut app.input_engine.key_events), expected);
        assert!(!app.keyboard_state.as_ref().unwrap().modifiers.has_any_active());
    }
}

#[test]
fn keyboard_mac_function_row_follows_system_preference_and_held_fn() {
    use crate::input::KEY_FN;

    let mut app = fixture();
    app.apply_layout("keyboard", &[ModeId::Keyboard], &PlatformQh::new());
    let function = keyboard_finger(app.keyboard_state.as_ref().unwrap(), 1, KEY_FN);
    // F1–F15 的 CGKeyCode；系统层 F3–F6 使用专用虚拟键，其余为 NX_KEYTYPE。
    let standard = [
        0x7a, 0x78, 0x63, 0x76, 0x60, 0x61, 0x62, 0x64, 0x65, 0x6d, 0x67, 0x6f,
        0x69, 0x6b, 0x71,
    ];
    let system = [3, 2, 0xa0, 0xb1, 0xb0, 0xb2, 18, 16, 17, 7, 1, 0];
    for preference in [false, true] {
        app.keyboard_state.as_mut().unwrap().window.needs_redraw = false;
        set_standard_function_keys(&mut app, preference);
        assert!(app.keyboard_state.as_ref().unwrap().window.needs_redraw);
        for held in [false, true] {
            if held {
                send(&mut app, function);
            }
            for (i, &cg) in standard.iter().enumerate() {
                let kb = app.keyboard_state.as_ref().unwrap();
                let key = keyboard_finger(kb, 2, KEYS_87[i + 1].keycode);
                send(&mut app, key);
                let action = preference == held && i < system.len();
                let repeat = action && matches!(i, 0 | 1 | 10 | 11);
                assert_eq!(app.keyboard_state.as_ref().unwrap().repeat_state.is_some(), repeat);
                send(&mut app, GgMacRawEvent { kind: GG_EV_MOUSE_UP, ..key });
                let keys = std::mem::take(&mut app.input_engine.key_events);
                let media = std::mem::take(&mut app.input_engine.media_events);
                if action && !(2..=5).contains(&i) {
                    let nx = system[i];
                    assert_eq!(media, [(nx, true, false, 0), (nx, false, false, 0)]);
                    assert!(keys.is_empty());
                } else {
                    let (code, flags) = if action { (system[i], 0x0080_0000) } else { (cg, 0) };
                    assert_eq!(keys, [(code, true, flags), (code, false, flags)]);
                    assert!(media.is_empty());
                }
            }
            if held {
                send(&mut app, GgMacRawEvent { kind: GG_EV_MOUSE_UP, ..function });
            }
            assert!(!app.keyboard_state.as_ref().unwrap().modifiers.has_any_active());
        }
    }
}

#[test]
fn keyboard_fn_one_shot_lock_and_unlock_do_not_trigger_globe() {
    use crate::input::{KEY_F8, KEY_FN};

    let mut app = fixture();
    app.apply_layout("keyboard", &[ModeId::Keyboard], &PlatformQh::new());
    let kb = app.keyboard_state.as_ref().unwrap();
    let function = keyboard_finger(kb, 1, KEY_FN);
    let f8 = keyboard_finger(kb, 2, KEY_F8);
    tap(&mut app, function);
    tap(&mut app, f8);
    tap(&mut app, f8);
    let standard = [(0x64, true, 0), (0x64, false, 0)];
    let play = [(16, true, false, 0), (16, false, false, 0)];
    assert_eq!(std::mem::take(&mut app.input_engine.key_events), standard);
    assert_eq!(std::mem::take(&mut app.input_engine.media_events), play);

    tap(&mut app, function);
    tap(&mut app, function);
    tap(&mut app, f8);
    tap(&mut app, f8);
    assert_eq!(std::mem::take(&mut app.input_engine.key_events), standard.repeat(2));
    assert!(app.input_engine.media_events.is_empty());
    tap(&mut app, function);
    tap(&mut app, f8);
    assert!(app.input_engine.key_events.is_empty());
    assert_eq!(app.input_engine.media_events, play);
}

#[test]
fn keyboard_fn_navigation_releases_the_resolved_key_after_fn_lifts_or_cancels() {
    use crate::input::{KEY_BACKSPACE, KEY_DOWN, KEY_FN, KEY_LEFT, KEY_RIGHT, KEY_UP};

    let mut app = fixture();
    app.apply_layout("keyboard", &[ModeId::Keyboard], &PlatformQh::new());
    let function = keyboard_finger(app.keyboard_state.as_ref().unwrap(), 1, KEY_FN);
    for kind in [GG_EV_MOUSE_UP, GG_EV_TOUCH_CANCEL] {
        set_standard_function_keys(&mut app, kind == GG_EV_TOUCH_CANCEL);
        for (code, cg) in [
            (KEY_BACKSPACE, 0x75), (KEY_LEFT, 0x73), (KEY_RIGHT, 0x77),
            (KEY_UP, 0x74), (KEY_DOWN, 0x79),
        ] {
            let nav = keyboard_finger(app.keyboard_state.as_ref().unwrap(), 2, code);
            send(&mut app, function);
            send(&mut app, nav);
            send(&mut app, GgMacRawEvent { kind, ..function });
            send(&mut app, GgMacRawEvent { kind, ..nav });
            assert_eq!(
                std::mem::take(&mut app.input_engine.key_events),
                [(cg, true, 0), (cg, false, 0)]
            );
            let kb = app.keyboard_state.as_ref().unwrap();
            assert!(kb.repeat_state.is_none());
            assert!(!kb.modifiers.has_any_active());
        }
    }
}

#[test]
fn keyboard_preference_change_during_press_keeps_the_two_outputs_independent() {
    use crate::input::KEY_F1;

    let mut app = fixture();
    app.apply_layout("keyboard", &[ModeId::Keyboard], &PlatformQh::new());
    let kb = app.keyboard_state.as_ref().unwrap();
    let brightness = keyboard_finger(kb, 1, KEY_F1);
    let f1 = keyboard_finger(kb, 2, KEY_F1);
    send(&mut app, brightness);
    set_standard_function_keys(&mut app, true);
    send(&mut app, f1);
    send(&mut app, GgMacRawEvent { kind: GG_EV_MOUSE_UP, ..brightness });
    assert_eq!(app.input_engine.media_events, [(3, true, false, 0), (3, false, false, 0)]);
    assert_eq!(app.input_engine.key_events, [(0x7a, true, 0)]);
    send(&mut app, GgMacRawEvent { kind: GG_EV_MOUSE_UP, ..f1 });
    assert_eq!(app.input_engine.key_events, [(0x7a, true, 0), (0x7a, false, 0)]);
}

#[test]
fn keyboard_media_repeat_and_cancel_keep_the_key_down_mapping() {
    use crate::input::{KEY_F12, KEY_FN};

    let mut app = fixture();
    let qh = PlatformQh::new();
    app.apply_layout("keyboard", &[ModeId::Keyboard], &qh);
    let kb = app.keyboard_state.as_ref().unwrap();
    let volume = keyboard_finger(kb, 1, KEY_F12);
    let function = keyboard_finger(kb, 2, KEY_FN);
    send(&mut app, volume);
    send(&mut app, function);
    let kb = app.keyboard_state.as_mut().unwrap();
    kb.repeat_state.as_mut().unwrap().next_fire_at = Instant::now();
    app.tick_timers_and_render(&PlatformConn, &qh);
    send(&mut app, GgMacRawEvent { kind: GG_EV_TOUCH_CANCEL, ..volume });
    assert!(app.keyboard_state.as_ref().unwrap().repeat_state.is_none());
    send(&mut app, GgMacRawEvent { kind: GG_EV_TOUCH_CANCEL, ..function });
    assert_eq!(app.input_engine.media_events, [
        (0, true, false, 0), (0, true, true, 0), (0, false, false, 0),
    ]);
    assert!(app.input_engine.key_events.is_empty());
}

#[test]
fn keyboard_secure_input_blocks_dictation_but_keeps_standard_f5() {
    use crate::input::{KEY_F5, KEY_FN};

    let mut app = fixture();
    app.apply_layout("keyboard", &[ModeId::Keyboard], &PlatformQh::new());
    app.context_engine.last_snapshot.is_secure_input = true;
    let kb = app.keyboard_state.as_ref().unwrap();
    let function = keyboard_finger(kb, 1, KEY_FN);
    let f5 = keyboard_finger(kb, 2, KEY_F5);
    tap(&mut app, f5);
    assert!(app.input_engine.key_events.is_empty());
    tap(&mut app, function);
    tap(&mut app, f5);
    assert_eq!(app.input_engine.key_events, [(0x60, true, 0), (0x60, false, 0)]);
}

#[test]
fn keyboard_cancelling_one_shift_keeps_the_opposite_side_pressed() {
    use crate::input::{KEY_A, KEY_LEFTSHIFT, KEY_RIGHTSHIFT};

    let mut app = fixture();
    app.apply_layout("keyboard", &[ModeId::Keyboard], &PlatformQh::new());
    let kb = app.keyboard_state.as_ref().unwrap();
    let left = keyboard_finger(kb, 1, KEY_LEFTSHIFT);
    let right = keyboard_finger(kb, 2, KEY_RIGHTSHIFT);
    let a = keyboard_finger(kb, 3, KEY_A);

    send(&mut app, right);
    send(&mut app, left);
    send(&mut app, GgMacRawEvent { kind: GG_EV_TOUCH_CANCEL, ..left });
    tap(&mut app, a);
    send(&mut app, GgMacRawEvent { kind: GG_EV_MOUSE_UP, ..right });
    assert_eq!(
        app.input_engine.key_events,
        [
            (0x3c, true, 0x0002_0004),
            (0x38, true, 0x0002_0006),
            (0x38, false, 0x0002_0004),
            (0x00, true, 0x0002_0004),
            (0x00, false, 0x0002_0004),
            (0x3c, false, 0),
        ]
    );
    assert!(!app.keyboard_state.as_ref().unwrap().modifiers.has_any_active());
}

#[test]
fn direct_multitouch_keyboard_supports_shift_chord_and_rollover_without_sticky_oneshot() {
    use crate::input::{ModKey, KEY_A, KEY_B, KEY_LEFTSHIFT};
    use crate::keyboard::StickyState;

    let mut app = fixture();
    let qh = PlatformQh::new();
    app.apply_layout("keyboard", &[ModeId::Keyboard], &qh);

    let (shift_down, a_down, b_down) = {
        let kb = app.keyboard_state.as_ref().unwrap();
        (
            keyboard_finger(kb, 1, KEY_LEFTSHIFT),
            keyboard_finger(kb, 2, KEY_A),
            keyboard_finger(kb, 3, KEY_B),
        )
    };

    // 1. touch_id = 1 按住左 Shift，touch_id = 2 点按字母 'a' -> 输出带 Shift 掩码的大写 A
    const CG_SHIFT: u64 = 0x0002_0000;
    send(&mut app, shift_down);
    assert_eq!(
        app.keyboard_state
            .as_ref()
            .unwrap()
            .modifiers
            .visual_state(ModKey::LeftShift),
        (true, StickyState::Off)
    );

    send(&mut app, a_down);
    send(
        &mut app,
        GgMacRawEvent {
            kind: GG_EV_MOUSE_UP,
            ..a_down
        },
    );
    // 松开 Shift -> 因为按住期间已组合 'a'，绝不能误进入 OneShot 粘滞态
    send(
        &mut app,
        GgMacRawEvent {
            kind: GG_EV_MOUSE_UP,
            ..shift_down
        },
    );

    assert_eq!(
        app.keyboard_state
            .as_ref()
            .unwrap()
            .modifiers
            .visual_state(ModKey::LeftShift),
        (false, StickyState::Off)
    );
    let keys = std::mem::take(&mut app.input_engine.key_events);
    // macOS CGKeyCode: LeftShift = 0x38, 'a' = 0x00
    let a_press = keys
        .iter()
        .find(|&&(kc, down, _)| kc == 0x00 && down)
        .expect("expected 'a' key down");
    assert_eq!(a_press.2 & 0xffff_0000, CG_SHIFT);
    assert!(
        keys.iter().any(|&(kc, down, _)| kc == 0x00 && !down),
        "expected 'a' key up"
    );
    assert_eq!(
        keys.last().map(|&(kc, down, flags)| (kc, down, flags & 0xffff_0000)),
        Some((0x38, false, 0)),
        "releasing Shift must emit clean modifier release with cleared flags"
    );

    // 2. 双指高速交替 rollover：touch_id = 2 按下 'a' 未松手时 touch_id = 3 按下 'b'，再依次抬起
    send(&mut app, a_down);
    send(&mut app, b_down);
    assert_eq!(app.keyboard_state.as_ref().unwrap().touches.len(), 2);
    send(
        &mut app,
        GgMacRawEvent {
            kind: GG_EV_MOUSE_UP,
            ..a_down
        },
    );
    send(
        &mut app,
        GgMacRawEvent {
            kind: GG_EV_MOUSE_UP,
            ..b_down
        },
    );
    assert!(app.keyboard_state.as_ref().unwrap().touches.is_empty());
    assert!(app.mac_direct_touches.is_empty());

    // macOS CGKeyCode: 'a' = 0x00, 'b' = 0x0B，且均不带残留 Shift 标志
    let rollover_keys = std::mem::take(&mut app.input_engine.key_events);
    let seq: Vec<(u16, bool, u64)> = rollover_keys
        .into_iter()
        .map(|(kc, down, fl)| (kc, down, fl & 0xffff_0000))
        .collect();
    assert_eq!(
        seq,
        vec![
            (0x00, true, 0),
            (0x0B, true, 0),
            (0x00, false, 0),
            (0x0B, false, 0),
        ]
    );
}

#[test]
fn drag_lock_tap_to_release_never_inherits_or_starts_a_double_tap() {
    let mut app = shortcut_fixture();
    let tp = app.trackpad_state.as_ref().unwrap();
    let lock = finger_id_on(1, &tp.window, tp.zones.btn_drag);
    let pad = finger_id_on(2, &tp.window, tp.zones.pad_rect);

    tap(&mut app, pad);
    app.input_engine.mouse_events.clear();
    tap(&mut app, lock);
    assert!(app.input_engine.drag_locked && app.input_engine.left_pressed);
    tap(&mut app, pad);
    assert!(!app.input_engine.drag_locked && !app.input_engine.left_pressed);
    assert_eq!(app.input_engine.mouse_events.len(), 2);
    assert!(app.input_engine.mouse_events[0].1 && !app.input_engine.mouse_events[1].1);
    send(&mut app, pad);
    assert!(!app.input_engine.left_pressed);
    send(&mut app, GgMacRawEvent { kind: GG_EV_MOUSE_UP, ..pad });
    assert_eq!(app.input_engine.mouse_events[2].3, 1, "new click sequence");
    send(&mut app, pad);
    assert!(app.input_engine.left_pressed, "ordinary double-tap drag still works");
    send(&mut app, GgMacRawEvent { kind: GG_EV_MOUSE_UP, ..pad });
    assert!(!app.input_engine.left_pressed);
}

#[test]
fn drag_lock_spans_strokes_without_a_text_selection_and_releases_at_the_final_position() {
    for unlock in [TrackpadHit::BtnLeft, TrackpadHit::BtnDragLock, TrackpadHit::MainPad] {
        let mut app = shortcut_fixture();
        assert!(!app.context_engine.last_snapshot.has_selected_text);
        let tp = app.trackpad_state.as_ref().unwrap();
        let lock = finger_id_on(1, &tp.window, tp.zones.btn_drag);
        let pad = finger_id_on(2, &tp.window, tp.zones.pad_rect);
        let left = finger_id_on(3, &tp.window, tp.zones.btn_left);
        tap(&mut app, lock);
        for _ in 0..3 {
            send(&mut app, pad);
            app.trackpad_state.as_mut().unwrap().last_drag_activity -= DRAG_LOCK_IDLE_TIMEOUT;
            let stroke = GgMacRawEvent {
                kind: GG_EV_MOUSE_DRAGGED,
                global_x: pad.global_x + 30.0,
                ..pad
            };
            send(&mut app, stroke);
            assert!(app.drag_lock_deadline().unwrap() > Instant::now());
            send(&mut app, GgMacRawEvent { kind: GG_EV_MOUSE_UP, ..stroke });
            assert!(app.input_engine.drag_locked && app.input_engine.left_pressed);
        }
        assert_eq!(app.input_engine.pointer_moves.len(), 3);
        assert!(app.input_engine.pointer_moves.iter().all(|m| m.1));
        let end = app.input_engine.target_cursor;
        let release = match unlock {
            TrackpadHit::BtnLeft => left,
            TrackpadHit::BtnDragLock => lock,
            _ => pad,
        };
        tap(&mut app, release);
        assert!(app.drag_lock_deadline().is_none() && !app.input_engine.left_pressed);
        assert_eq!(app.input_engine.mouse_events.len(), 2);
        assert_eq!(app.input_engine.mouse_events[1], (0, false, end, 1, 0));
    }
}

#[test]
fn drag_lock_manual_unlock_consumes_a_concurrent_pad_tap() {
    let mut app = shortcut_fixture();
    let tp = app.trackpad_state.as_ref().unwrap();
    let lock = finger_id_on(1, &tp.window, tp.zones.btn_drag);
    let pad = finger_id_on(2, &tp.window, tp.zones.pad_rect);
    let left = finger_id_on(3, &tp.window, tp.zones.btn_left);
    for button in [lock, left] {
        app.input_engine.mouse_events.clear();
        tap(&mut app, lock);
        send(&mut app, pad);
        tap(&mut app, button);
        send(&mut app, GgMacRawEvent { kind: GG_EV_MOUSE_UP, ..pad });
        assert_eq!(app.input_engine.mouse_events.len(), 2);
        assert!(!app.input_engine.left_pressed && app.mac_direct_touches.is_empty());
    }
}

#[test]
fn drag_lock_timeout_recovers_without_a_final_event_and_ignores_late_releases() {
    for missing_up in [None, Some(GG_DIRECT_TOUCH | 1), Some(0)] {
        let mut app = shortcut_fixture();
        app.config.smart_context.enabled = false;
        app.config.trackpad.cursor_locator = "off".into();
        app.close_cursor_beacon();
        let tp = app.trackpad_state.as_ref().unwrap();
        let lock = finger_id_on(1, &tp.window, tp.zones.btn_drag);
        let pad = finger_id_on(2, &tp.window, tp.zones.pad_rect);
        tap(&mut app, lock);
        if let Some(flags) = missing_up {
            send(&mut app, GgMacRawEvent { flags, ..pad });
        }
        let qh = PlatformQh::new();
        app.tick_timers_and_render(&PlatformConn, &qh);
        assert!(app.input_engine.drag_locked);
        assert!((1..=6000).contains(&app.next_timeout_ms()));
        app.trackpad_state.as_mut().unwrap().last_drag_activity -= DRAG_LOCK_IDLE_TIMEOUT;
        assert_eq!(app.next_timeout_ms(), 1);
        app.tick_timers_and_render(&PlatformConn, &qh);
        assert!(!app.input_engine.left_pressed && !app.input_engine.drag_locked);
        assert!(app.mac_direct_touches.is_empty() && app.mac_pointer_grab.is_none());
        assert!(app.trackpad_state.as_ref().unwrap().touches.is_empty());
        assert_eq!(app.next_timeout_ms(), -1);
        if let Some(flags) = missing_up {
            send(&mut app, GgMacRawEvent { flags, kind: GG_EV_MOUSE_UP, ..pad });
        }
        assert_eq!(app.input_engine.mouse_events.len(), 2);
        tap(&mut app, pad);
        assert_eq!(app.input_engine.mouse_events.len(), 4);
    }
}

#[test]
fn drag_lock_interrupt_preserves_unrelated_contacts_and_is_idempotent() {
    let mut app = fixture();
    app.apply_layout("mouse+keyboard", &[ModeId::Mouse, ModeId::Keyboard], &PlatformQh::new());
    let kb = app.keyboard_state.as_ref().unwrap();
    let shift = keyboard_finger(kb, 4, crate::input::KEY_RIGHTSHIFT);
    let tp = app.trackpad_state.as_ref().unwrap();
    let lock = finger_id_on(1, &tp.window, tp.zones.btn_drag);
    let pad = finger_id_on(2, &tp.window, tp.zones.pad_rect);
    let esc = finger_id_on(3, &tp.window, tp.zones.shortcut_buttons().next().unwrap().1);
    let interrupt = GgMacRawEvent {
        kind: crate::macos::GG_EV_CANCEL_DRAG_LOCK,
        ..Default::default()
    };
    tap(&mut app, lock);
    send(&mut app, shift);
    send(&mut app, pad);
    send(&mut app, esc);
    send(&mut app, GgMacRawEvent { kind: GG_EV_TOUCH_CANCEL, ..esc });
    assert!(app.input_engine.drag_locked);
    send(&mut app, interrupt);
    send(&mut app, interrupt);
    assert!(app.mac_direct_touches.contains_key(&shift.touch_id));
    assert_eq!(app.mac_direct_touches.len(), 1);
    assert_eq!(app.input_engine.mouse_events.len(), 2);
    assert!(!app.input_engine.drag_locked && !app.input_engine.left_pressed);
    send(&mut app, GgMacRawEvent { kind: GG_EV_MOUSE_UP, ..shift });
    tap(&mut app, lock);
    tap(&mut app, esc);
    assert!(!app.input_engine.drag_locked && !app.input_engine.left_pressed);
    assert_eq!(app.input_engine.mouse_events.len(), 4);
    assert_eq!(app.input_engine.key_events.last(), Some(&(0x35, false, 0)));
}

#[test]
fn drag_lock_cancel_during_button_or_pad_contact_releases_once() {
    for cancel_pad in [false, true] {
        let mut app = shortcut_fixture();
        let tp = app.trackpad_state.as_ref().unwrap();
        let lock = finger_id_on(1, &tp.window, tp.zones.btn_drag);
        let pad = finger_id_on(2, &tp.window, tp.zones.pad_rect);
        let contact = if cancel_pad {
            tap(&mut app, lock);
            pad
        } else {
            lock
        };
        send(&mut app, contact);
        assert!(app.input_engine.drag_locked);
        send(&mut app, GgMacRawEvent { kind: GG_EV_TOUCH_CANCEL, ..contact });
        assert!(!app.input_engine.drag_locked && !app.input_engine.left_pressed);
        send(&mut app, GgMacRawEvent { kind: GG_EV_MOUSE_UP, ..contact });
        assert_eq!(app.input_engine.mouse_events.len(), 2);
        assert!(!app.input_engine.mouse_events[1].1);
    }
}

#[test]
fn direct_multitouch_trackpad_supports_btn_left_drag_two_finger_scroll_and_two_finger_right_click() {
    let mut app = fixture();
    let qh = PlatformQh::new();
    app.config.trackpad.acceleration = 0.0;
    app.config.trackpad.sensitivity = 2.0;
    app.ensure_trackpad_window(
        PanelPlacement {
            x: 900,
            y: 120,
            scale: 1.0,
        },
        &qh,
    );

    let (btn_left_ev, pad_f1, pad_f2) = {
        let tp = app.trackpad_state.as_ref().unwrap();
        let pr = tp.zones.pad_rect;
        let p1 = finger_id(
            2,
            &tp.window,
            tp.window.pos.active_x as f64 + pr.0 + pr.2 * 0.35,
            tp.window.pos.active_y as f64 + pr.1 + pr.3 * 0.45,
        );
        let p2 = finger_id(
            3,
            &tp.window,
            tp.window.pos.active_x as f64 + pr.0 + pr.2 * 0.65,
            tp.window.pos.active_y as f64 + pr.1 + pr.3 * 0.45,
        );
        (finger_id_on(1, &tp.window, tp.zones.btn_left), p1, p2)
    };

    // 1. 一指按住底部 [左键] (touch_id = 1) + 另一指在 MainPad 滑动框选 (touch_id = 2)
    send(&mut app, btn_left_ev);
    assert!(app.input_engine.left_pressed);
    assert_eq!(app.input_engine.mouse_events.len(), 1);
    assert_eq!(app.input_engine.mouse_events[0].0, 0);
    assert!(app.input_engine.mouse_events[0].1);

    send(&mut app, pad_f1);
    send(
        &mut app,
        GgMacRawEvent {
            kind: GG_EV_MOUSE_DRAGGED,
            global_x: pad_f1.global_x + 20.0,
            global_y: pad_f1.global_y + 15.0,
            ..pad_f1
        },
    );
    assert_eq!(app.input_engine.target_cursor, (740.0, 430.0));
    assert!(app.input_engine.left_pressed);
    assert_eq!(app.input_engine.pointer_moves, [((740.0, 430.0), true)]);

    // 先抬起 MainPad 滑动手指 (touch_id = 2) -> 左键必须保持按住直到 BtnLeft 手指松开
    send(
        &mut app,
        GgMacRawEvent {
            kind: GG_EV_MOUSE_UP,
            global_x: pad_f1.global_x + 20.0,
            global_y: pad_f1.global_y + 15.0,
            ..pad_f1
        },
    );
    assert!(
        app.input_engine.left_pressed,
        "lifting MainPad finger while BtnLeft finger is still held must not release left mouse button"
    );

    // 再松开 BtnLeft 手指 (touch_id = 1) -> 释放左键
    send(
        &mut app,
        GgMacRawEvent {
            kind: GG_EV_MOUSE_UP,
            ..btn_left_ev
        },
    );
    assert!(!app.input_engine.left_pressed);
    assert_eq!(app.input_engine.mouse_events.len(), 2);
    assert!(!app.input_engine.mouse_events[1].1);

    // 2. MainPad 双指同时落屏滑动 -> 触发平滑滚轮且不移动光标、不误触点击
    app.input_engine.mouse_events.clear();
    app.input_engine.scroll_events.clear();
    let s1 = GgMacRawEvent {
        touch_id: 4,
        ..pad_f1
    };
    let s2 = GgMacRawEvent {
        touch_id: 5,
        ..pad_f2
    };
    send(&mut app, s1);
    send(&mut app, s2);
    assert!(app.trackpad_state.as_ref().unwrap().two_finger_gesture);
    send(
        &mut app,
        GgMacRawEvent {
            kind: GG_EV_MOUSE_DRAGGED,
            global_y: s1.global_y + 28.0,
            ..s1
        },
    );
    send(
        &mut app,
        GgMacRawEvent {
            kind: GG_EV_MOUSE_DRAGGED,
            global_y: s2.global_y + 28.0,
            ..s2
        },
    );
    assert!(
        !app.input_engine.scroll_events.is_empty(),
        "two-finger MainPad drag must emit pixel scroll events"
    );
    assert_eq!(
        app.input_engine.target_cursor,
        (740.0, 430.0),
        "two-finger scroll must not move the virtual cursor"
    );
    send(
        &mut app,
        GgMacRawEvent {
            kind: GG_EV_MOUSE_UP,
            global_y: s1.global_y + 28.0,
            ..s1
        },
    );
    send(
        &mut app,
        GgMacRawEvent {
            kind: GG_EV_MOUSE_UP,
            global_y: s2.global_y + 28.0,
            ..s2
        },
    );
    assert!(
        app.input_engine.mouse_events.is_empty(),
        "ending a two-finger scroll must not emit a click"
    );

    // 3. MainPad 双指轻点立即抬起 -> 触发右键单击（btn == 1），绝不误触发单指左键
    let r1 = GgMacRawEvent {
        touch_id: 6,
        ..pad_f1
    };
    let r2 = GgMacRawEvent {
        touch_id: 7,
        ..pad_f2
    };
    send(&mut app, r1);
    send(&mut app, r2);
    send(
        &mut app,
        GgMacRawEvent {
            kind: GG_EV_MOUSE_UP,
            ..r1
        },
    );
    send(
        &mut app,
        GgMacRawEvent {
            kind: GG_EV_MOUSE_UP,
            ..r2
        },
    );
    assert_eq!(app.input_engine.mouse_events.len(), 2);
    assert_eq!(
        (
            app.input_engine.mouse_events[0].0,
            app.input_engine.mouse_events[0].1,
            app.input_engine.mouse_events[1].0,
            app.input_engine.mouse_events[1].1,
        ),
        (1, true, 1, false),
        "two-finger tap on MainPad must emit right-button down and up"
    );
    assert!(app.mac_direct_touches.is_empty());
}

#[test]
fn direct_multitouch_cross_panel_synergy_and_touch_cancel_release_cleanly() {
    use crate::input::{ModKey, KEY_A, KEY_RIGHTSHIFT};
    use crate::keyboard::StickyState;

    let mut app = fixture();
    let qh = PlatformQh::new();
    app.config.trackpad.acceleration = 0.0;
    app.config.trackpad.sensitivity = 2.0;
    app.apply_layout("mouse+keyboard", &[ModeId::Mouse, ModeId::Keyboard], &qh);

    let (kb_shift, kb_a, tp_pad, tp_btn_left) = {
        let kb = app.keyboard_state.as_ref().unwrap();
        let tp = app.trackpad_state.as_ref().unwrap();
        (
            keyboard_finger(kb, 1, KEY_RIGHTSHIFT),
            keyboard_finger(kb, 2, KEY_A),
            finger_id_on(3, &tp.window, tp.zones.pad_rect),
            finger_id_on(4, &tp.window, tp.zones.btn_left),
        )
    };

    // 1. 左手在 87 键按住右 Shift (touch_id = 1)，右手在触控板移动并轻点点击 -> 点击携带 Shift 标志，松开 Shift 不进 OneShot
    const CG_RIGHT_SHIFT: u64 = 0x0002_0004;
    send(&mut app, kb_shift);
    send(&mut app, tp_pad);
    send(
        &mut app,
        GgMacRawEvent {
            kind: GG_EV_MOUSE_DRAGGED,
            global_x: tp_pad.global_x + 15.0,
            global_y: tp_pad.global_y - 10.0,
            ..tp_pad
        },
    );
    send(
        &mut app,
        GgMacRawEvent {
            kind: GG_EV_MOUSE_UP,
            global_x: tp_pad.global_x + 15.0,
            global_y: tp_pad.global_y - 10.0,
            ..tp_pad
        },
    );
    assert_eq!(app.input_engine.target_cursor, (730.0, 380.0));

    // 右手在按住 Shift 期间轻点触控板执行 Shift + 左键单击
    app.input_engine.mouse_events.clear();
    let tp_tap = GgMacRawEvent {
        touch_id: 5,
        ..tp_pad
    };
    tap(&mut app, tp_tap);
    assert_eq!(app.input_engine.mouse_events.len(), 2);
    assert_eq!(app.input_engine.mouse_events[0].0, 0);
    assert_eq!(app.input_engine.mouse_events[0].4, CG_RIGHT_SHIFT);

    send(
        &mut app,
        GgMacRawEvent {
            kind: GG_EV_MOUSE_UP,
            ..kb_shift
        },
    );
    assert_eq!(
        app.keyboard_state
            .as_ref()
            .unwrap()
            .modifiers
            .visual_state(ModKey::RightShift),
        (false, StickyState::Off),
        "releasing Shift after cross-panel Shift+Click must not latch OneShot sticky"
    );

    // 2. 跨面板多触点按住期间收到分路 GG_EV_TOUCH_CANCEL -> 精准释放对应触点，绝不卡住修饰键或鼠标左键
    app.input_engine.key_events.clear();
    let c_shift = GgMacRawEvent {
        touch_id: 10,
        ..kb_shift
    };
    let c_a = GgMacRawEvent {
        touch_id: 11,
        ..kb_a
    };
    let c_left = GgMacRawEvent {
        touch_id: 12,
        ..tp_btn_left
    };
    send(&mut app, c_shift);
    send(&mut app, c_a);
    send(&mut app, c_left);
    assert!(app.input_engine.left_pressed);
    assert_eq!(app.mac_direct_touches.len(), 3);

    // 先取消字母 'a' (touch_id = 11)：Shift 与触控板左键仍保持按住
    send(
        &mut app,
        GgMacRawEvent {
            kind: GG_EV_TOUCH_CANCEL,
            ..c_a
        },
    );
    assert!(app.input_engine.left_pressed);
    assert_eq!(
        app.keyboard_state
            .as_ref()
            .unwrap()
            .modifiers
            .visual_state(ModKey::RightShift),
        (true, StickyState::Off)
    );

    // 再取消 Shift (touch_id = 10)：立即释放 Shift 且不进入 OneShot，触控板左键仍按住
    send(
        &mut app,
        GgMacRawEvent {
            kind: GG_EV_TOUCH_CANCEL,
            ..c_shift
        },
    );
    assert_eq!(
        app.keyboard_state
            .as_ref()
            .unwrap()
            .modifiers
            .visual_state(ModKey::RightShift),
        (false, StickyState::Off)
    );
    assert!(app.input_engine.left_pressed);

    // 最后取消触控板左键 (touch_id = 12)：彻底释放左键与全部直触状态
    send(
        &mut app,
        GgMacRawEvent {
            kind: GG_EV_TOUCH_CANCEL,
            ..c_left
        },
    );
    assert!(!app.input_engine.left_pressed);
    assert!(app.keyboard_state.as_ref().unwrap().touches.is_empty());
    assert!(app.trackpad_state.as_ref().unwrap().touches.is_empty());
    assert!(app.mac_direct_touches.is_empty());

    // 3. 单指交互组件（悬浮球拖拽）忽略额外第 2 根直触手指干扰，仅原 touch_id 驱动与释放
    let ball_f1 = finger_id(20, app.ball_win.as_ref().unwrap(), 1288.0, 632.0);
    let ball_f2 = finger_id(21, app.ball_win.as_ref().unwrap(), 1292.0, 636.0);
    send(&mut app, ball_f1);
    send(
        &mut app,
        GgMacRawEvent {
            kind: GG_EV_MOUSE_DRAGGED,
            global_x: 1200.0,
            global_y: 520.0,
            ..ball_f1
        },
    );
    let dragged_pos = (
        app.ball_win.as_ref().unwrap().pos.target_x,
        app.ball_win.as_ref().unwrap().pos.target_y,
    );
    // 第 2 根手指按下、远距离拖拽并抬起，不得干扰原拖拽坐标或提前结束拖拽
    send(&mut app, ball_f2);
    send(
        &mut app,
        GgMacRawEvent {
            kind: GG_EV_MOUSE_DRAGGED,
            global_x: 400.0,
            global_y: 200.0,
            ..ball_f2
        },
    );
    send(
        &mut app,
        GgMacRawEvent {
            kind: GG_EV_MOUSE_UP,
            global_x: 400.0,
            global_y: 200.0,
            ..ball_f2
        },
    );
    assert!(matches!(
        app.ball_gesture,
        BallGesture::Dragging {
            touch_id: Some(20),
            ..
        }
    ));
    assert_eq!(
        (
            app.ball_win.as_ref().unwrap().pos.target_x,
            app.ball_win.as_ref().unwrap().pos.target_y,
        ),
        dragged_pos
    );

    send(
        &mut app,
        GgMacRawEvent {
            kind: GG_EV_MOUSE_UP,
            global_x: 1200.0,
            global_y: 520.0,
            ..ball_f1
        },
    );
    assert!(matches!(app.ball_gesture, BallGesture::Idle));
    assert!(app.mac_direct_touches.is_empty());
}

#[test]
fn direct_touch_deduplicates_synthetic_mouse_events_and_restores_normal_mouse_afterward() {
    let mut app = fixture();
    let qh = PlatformQh::new();
    app.apply_layout("mouse+keyboard", &[ModeId::Mouse, ModeId::Keyboard], &qh);

    let (kb_a, tp_right) = {
        let kb = app.keyboard_state.as_ref().unwrap();
        let tp = app.trackpad_state.as_ref().unwrap();
        (
            keyboard_finger(kb, 1, crate::input::KEY_A),
            finger_id_on(2, &tp.window, tp.zones.btn_right),
        )
    };

    // 1. 直触按住 'a' 期间，系统合成的非直触鼠标事件 (flags = 0, touch_id = 0) 必须被完全去重屏蔽
    app.input_engine.key_events.clear();
    app.input_engine.mouse_events.clear();
    send(&mut app, kb_a);
    assert_eq!(app.input_engine.key_events.len(), 1);

    let synth_kb_mouse = GgMacRawEvent {
        touch_id: 0,
        flags: 0,
        ..kb_a
    };
    send(&mut app, synth_kb_mouse);
    send(
        &mut app,
        GgMacRawEvent {
            kind: GG_EV_MOUSE_DRAGGED,
            global_x: synth_kb_mouse.global_x + 5.0,
            ..synth_kb_mouse
        },
    );
    send(
        &mut app,
        GgMacRawEvent {
            kind: GG_EV_MOUSE_UP,
            ..synth_kb_mouse
        },
    );

    let synth_tp_mouse = GgMacRawEvent {
        touch_id: 0,
        flags: 0,
        ..tp_right
    };
    send(&mut app, synth_tp_mouse);
    send(
        &mut app,
        GgMacRawEvent {
            kind: GG_EV_MOUSE_UP,
            ..synth_tp_mouse
        },
    );

    assert!(app.mac_pointer_grab.is_none());
    assert_eq!(
        app.input_engine.key_events.len(),
        1,
        "synthetic mouse events during active direct touch must neither double-press nor release 'a'"
    );
    assert!(
        app.input_engine.mouse_events.is_empty(),
        "synthetic mouse click on trackpad during direct touch must be ignored"
    );

    // 结束直触 'a'
    send(
        &mut app,
        GgMacRawEvent {
            kind: GG_EV_MOUSE_UP,
            ..kb_a
        },
    );
    assert_eq!(app.input_engine.key_events.len(), 2);
    assert!(app.mac_direct_touches.is_empty());

    // 2. 直触全部结束后，常规非直触鼠标（touch_id = 0 -> 映射 -100）立即 100% 恢复正常工作
    send(&mut app, synth_tp_mouse);
    assert!(app.mac_pointer_grab.is_some());
    assert!(
        app.trackpad_state
            .as_ref()
            .unwrap()
            .touches
            .contains_key(&-100),
        "normal mouse down must bind to touch_id -100 once direct touches have ended"
    );
    assert_eq!(app.input_engine.mouse_events.len(), 2);
    assert_eq!(app.input_engine.mouse_events[0].0, 1);

    send(
        &mut app,
        GgMacRawEvent {
            kind: GG_EV_MOUSE_UP,
            ..synth_tp_mouse
        },
    );
    assert!(app.mac_pointer_grab.is_none());
    assert!(app.trackpad_state.as_ref().unwrap().touches.is_empty());
}

#[test]
fn tray_events_toggle_hide_ball_auto_unhide_on_panel_or_reset_and_open_settings() {
    use crate::linux_tray::TrayEvent;

    let mut app = fixture();
    let conn = PlatformConn;
    let qh = PlatformQh::new();
    app.apply_layout("mouse", &[ModeId::Mouse], &qh);
    assert!(app.trackpad_state.is_some());
    assert!(!app.is_ball_hidden());

    // 1. 顶栏托盘切换隐藏悬浮球：收起已打开面板并标记浮球隐藏
    app.handle_tray_event(TrayEvent::ToggleHideBall, &conn, &qh);
    assert!(app.is_ball_hidden());
    assert!(app.trackpad_state.is_none());

    // 2. 悬浮球隐藏期间从顶栏托盘触发「展开 / 收起工作台」：自动恢复显示浮球并展开上次面板布局
    app.handle_tray_event(TrayEvent::TogglePanel, &conn, &qh);
    assert!(!app.is_ball_hidden());
    assert!(app.trackpad_state.is_some());

    // 3. 顶栏托盘打开偏好设置中心
    assert!(app.settings_state.is_none());
    app.handle_tray_event(TrayEvent::OpenSettings, &conn, &qh);
    assert!(app.settings_state.is_some());

    // 4. 即使浮球被拖偏且处于隐藏态，从顶栏托盘触发「重置位置」也应自动恢复浮球并复位默认坐标
    if let Some(bw) = &mut app.ball_win {
        bw.pos = SyncedPos::new(24, 24);
    }
    app.handle_tray_event(TrayEvent::ToggleHideBall, &conn, &qh);
    assert!(app.is_ball_hidden());
    app.handle_tray_event(TrayEvent::ResetPos, &conn, &qh);
    assert!(!app.is_ball_hidden());
    let bw = app.ball_win.as_ref().expect("ball window exists");
    assert_ne!((bw.pos.target_x, bw.pos.target_y), (24, 24));
}

#[test]
fn direct_pad_commits_one_move_per_stroke_even_without_locator_or_on_cancel_and_close() {
    for mode in ["beacon_and_halo", "beacon_only", "off"] {
        let mut app = fixture();
        let qh = PlatformQh::new();
        app.config.trackpad.cursor_locator = mode.into();
        app.config.trackpad.acceleration = 0.0;
        app.config.trackpad.sensitivity = 1.0;
        app.ensure_trackpad_window(PanelPlacement { x: 880, y: 60, scale: 1.0 }, &qh);
        let tp = app.trackpad_state.as_ref().unwrap();
        let mut ev = finger_id_on(1, &tp.window, tp.zones.pad_rect);
        send(&mut app, ev);
        ev.kind = GG_EV_MOUSE_DRAGGED;
        for _ in 0..80 {
            ev.global_x += 1.0;
            send(&mut app, ev);
        }
        assert_eq!(app.input_engine.target_cursor, (780.0, 400.0));
        assert!(app.input_engine.pointer_moves.is_empty());
        send(&mut app, GgMacRawEvent { kind: GG_EV_TOUCH_CANCEL, ..ev });
        assert_eq!(app.input_engine.pointer_moves, [((780.0, 400.0), false)]);
        assert!(!app.input_engine.finish_direct_move());
        assert!(app.input_engine.mouse_events.is_empty());

        ev.touch_id = 2;
        send(&mut app, GgMacRawEvent { kind: GG_EV_MOUSE_DOWN, ..ev });
        ev.global_y += 15.0;
        send(&mut app, ev);
        assert_eq!(app.input_engine.pointer_moves.len(), 1);
        app.collapse_all_panels();
        assert_eq!(app.input_engine.pointer_moves[1], ((780.0, 415.0), false));
        assert!(!app.input_engine.finish_direct_move());
        assert!(app.cursor_beacon_state.is_none());
    }
}

#[test]
fn direct_pad_hands_off_to_second_finger_and_keeps_mouse_motion_live() {
    let mut app = fixture();
    let qh = PlatformQh::new();
    app.config.trackpad.acceleration = 0.0;
    app.config.trackpad.sensitivity = 1.0;
    app.ensure_trackpad_window(PanelPlacement { x: 880, y: 60, scale: 1.0 }, &qh);
    let tp = app.trackpad_state.as_ref().unwrap();
    let pad = finger_id_on(1, &tp.window, tp.zones.pad_rect);
    let left = finger_id_on(2, &tp.window, tp.zones.btn_left);
    let mut motion = GgMacRawEvent {
        kind: GG_EV_MOUSE_DRAGGED,
        global_x: pad.global_x + 20.0,
        ..pad
    };
    send(&mut app, pad);
    send(&mut app, motion);
    assert!(app.input_engine.pointer_moves.is_empty());
    send(&mut app, left);
    assert_eq!(app.input_engine.pointer_moves, [((720.0, 400.0), false)]);
    assert_eq!(app.input_engine.mouse_events[0].2, (720.0, 400.0));
    motion.global_x += 15.0;
    send(&mut app, motion);
    assert_eq!(app.input_engine.pointer_moves[1], ((735.0, 400.0), true));
    send(&mut app, GgMacRawEvent { kind: GG_EV_MOUSE_UP, ..motion });
    send(&mut app, GgMacRawEvent { kind: GG_EV_MOUSE_UP, ..left });
    assert_eq!(app.input_engine.pointer_moves.len(), 2);
    app.input_engine.move_pointer_accel(3.0, -2.0, 1.0, 0.0, false);
    assert_eq!(app.input_engine.pointer_moves[2], ((738.0, 398.0), false));
    assert!(!app.input_engine.finish_direct_move());
}

#[test]
fn trackpad_cursor_beacon_converges_on_open_respects_1500ms_cooldown_disruption_and_shake() {
    let mut app = fixture();
    let qh = PlatformQh::new();
    app.config.trackpad.acceleration = 0.0;
    app.config.trackpad.sensitivity = 2.0;
    app.input_engine.set_external_target(640.0, 420.0);

    // 1. 刚展开触控板：立即在外部光标处创建点击穿透定位浮窗并播放向心聚拢信标 + 待机停泊环
    app.ensure_trackpad_window(
        PanelPlacement {
            x: 900,
            y: 120,
            scale: 1.0,
        },
        &qh,
    );
    let half = CURSOR_BEACON_WIN_SIZE as i32 / 2;
    {
        let cb = app
            .cursor_beacon_state
            .as_ref()
            .expect("cursor beacon overlay must open with trackpad");
        assert_eq!(cb.window.role, SurfaceRole::CursorBeacon);
        assert_eq!((cb.window.pos.target_x, cb.window.pos.target_y), (640 - half, 420 - half));
        assert_eq!(cb.visual.beacon_progress, Some(0.0));
        assert!(cb.visual.show_halo);
    }

    // 推进聚拢动画至中段 -> 结束 -> 静置 6s 自动温和降暗
    let started = app
        .cursor_beacon_state
        .as_ref()
        .unwrap()
        .beacon_started_at
        .unwrap();
    app.tick_cursor_beacon_timers(started + Duration::from_millis(120));
    let mid_p = app
        .cursor_beacon_state
        .as_ref()
        .unwrap()
        .visual
        .beacon_progress
        .expect("beacon should still be animating at 120ms");
    assert!(mid_p > 0.4 && mid_p < 0.6, "unexpected mid progress {mid_p}");

    let settled_at = started + Duration::from_millis(CURSOR_BEACON_DURATION_MS + 10);
    app.tick_cursor_beacon_timers(settled_at);
    {
        let cb = app.cursor_beacon_state.as_ref().unwrap();
        assert_eq!(cb.visual.beacon_progress, None);
        assert!(cb.visual.show_halo);
        assert!(!cb.visual.halo_dimmed);
    }
    let halo_since = app
        .cursor_beacon_state
        .as_ref()
        .unwrap()
        .halo_idle_since
        .unwrap();
    app.tick_cursor_beacon_timers(
        halo_since + Duration::from_millis(CURSOR_HALO_DIM_AFTER_MS + 20),
    );
    assert!(app.cursor_beacon_state.as_ref().unwrap().visual.halo_dimmed);

    // 2. 首次落指滑动并松开后，400ms (< 1.5s) 内连续换指再次触摸 MainPad：不重复闪烁聚拢信标，滑动期间隐藏停泊环
    let pad_touch = {
        let tp = app.trackpad_state.as_ref().unwrap();
        finger_id_on(1, &tp.window, tp.zones.pad_rect)
    };
    send(&mut app, pad_touch);
    send(
        &mut app,
        GgMacRawEvent {
            kind: GG_EV_MOUSE_DRAGGED,
            global_x: pad_touch.global_x + 20.0,
            global_y: pad_touch.global_y + 10.0,
            ..pad_touch
        },
    );
    send(
        &mut app,
        GgMacRawEvent {
            kind: GG_EV_MOUSE_UP,
            global_x: pad_touch.global_x + 20.0,
            global_y: pad_touch.global_y + 10.0,
            ..pad_touch
        },
    );
    assert_eq!(app.input_engine.target_cursor, (680.0, 440.0));
    assert!(
        app.cursor_beacon_state.as_ref().unwrap().visual.show_halo,
        "lifting finger must restore parking halo at updated cursor position"
    );
    assert_eq!(
        (
            app.cursor_beacon_state.as_ref().unwrap().window.pos.target_x,
            app.cursor_beacon_state.as_ref().unwrap().window.pos.target_y,
        ),
        (680 - half, 440 - half)
    );

    // 模拟仅间隔 400ms 换指再触
    app.last_pad_touch_ended_at = Some(Instant::now() - Duration::from_millis(400));
    let quick_retouch = GgMacRawEvent {
        touch_id: 2,
        ..pad_touch
    };
    send(&mut app, quick_retouch);
    {
        let cb = app.cursor_beacon_state.as_ref().unwrap();
        assert_eq!(
            cb.visual.beacon_progress, None,
            "retouching MainPad within 1.5s cooldown must not re-fire beacon"
        );
        assert!(
            !cb.visual.show_halo,
            "touching MainPad must hide idle parking halo during active control"
        );
    }

    // 3. 在滑动中快速左右往复摇晃手指（>= 3 次 >=14px 折返）-> 主动重触发向心聚拢信标
    let mut cur_x = quick_retouch.global_x;
    for delta in [26.0, -30.0, 30.0, -30.0] {
        cur_x += delta;
        send(
            &mut app,
            GgMacRawEvent {
                kind: GG_EV_MOUSE_DRAGGED,
                global_x: cur_x,
                ..quick_retouch
            },
        );
    }
    assert_eq!(
        app.cursor_beacon_state
            .as_ref()
            .unwrap()
            .visual
            .beacon_progress,
        Some(0.0),
        "rapid horizontal finger shake on MainPad must trigger beacon on demand"
    );
    send(
        &mut app,
        GgMacRawEvent {
            kind: GG_EV_MOUSE_UP,
            global_x: cur_x,
            ..quick_retouch
        },
    );

    // 4. 间隔满 1.5s 后再次落指 MainPad -> 正常触发向心聚拢信标
    let finish_shake = Instant::now() + Duration::from_millis(CURSOR_BEACON_DURATION_MS + 20);
    app.tick_cursor_beacon_timers(finish_shake);
    app.last_pad_touch_ended_at =
        Some(Instant::now() - Duration::from_millis(CURSOR_BEACON_COOLDOWN_MS + 60));
    let cooled_touch = GgMacRawEvent {
        touch_id: 3,
        ..pad_touch
    };
    send(&mut app, cooled_touch);
    assert_eq!(
        app.cursor_beacon_state
            .as_ref()
            .unwrap()
            .visual
            .beacon_progress,
        Some(0.0),
        "touching MainPad after >= 1.5s idle cooldown must trigger converging beacon"
    );
    send(
        &mut app,
        GgMacRawEvent {
            kind: GG_EV_MOUSE_UP,
            ..cooled_touch
        },
    );
    app.tick_cursor_beacon_timers(
        Instant::now() + Duration::from_millis(CURSOR_BEACON_DURATION_MS + 20),
    );

    // 5. 外部触屏/点击（或键盘输入）打断后，即便未满 1.5s 再次触摸 MainPad 也立即触发聚拢定位，且停泊环同步跳到新外部落点
    app.last_pad_touch_ended_at = Some(Instant::now() - Duration::from_millis(200));
    send(
        &mut app,
        GgMacRawEvent {
            kind: crate::macos::GG_EV_EXTERNAL_MOUSE_DOWN,
            global_x: 310.0,
            global_y: 260.0,
            ..GgMacRawEvent::default()
        },
    );
    assert_eq!(
        (
            app.cursor_beacon_state.as_ref().unwrap().window.pos.target_x,
            app.cursor_beacon_state.as_ref().unwrap().window.pos.target_y,
        ),
        (310 - half, 260 - half)
    );
    let after_ext_touch = GgMacRawEvent {
        touch_id: 4,
        ..pad_touch
    };
    send(&mut app, after_ext_touch);
    assert_eq!(
        app.cursor_beacon_state
            .as_ref()
            .unwrap()
            .visual
            .beacon_progress,
        Some(0.0),
        "external click/keyboard disruption must bypass 1.5s cooldown on next MainPad touch"
    );
    send(
        &mut app,
        GgMacRawEvent {
            kind: GG_EV_MOUSE_UP,
            ..after_ext_touch
        },
    );
}

#[test]
fn trackpad_cursor_locator_settings_modes_switch_persist_and_cleanup_on_close() {
    let mut app = fixture();
    let qh = PlatformQh::new();
    let tmp_cfg = std::env::temp_dir().join(format!(
        "gesturegear-test-trackpad-locator-{}.toml",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&tmp_cfg);
    app.config_path = tmp_cfg.clone();
    app.input_engine.set_external_target(520.0, 360.0);

    app.ensure_trackpad_window(
        PanelPlacement {
            x: 880,
            y: 80,
            scale: 1.0,
        },
        &qh,
    );
    assert_eq!(
        app.config.trackpad.locator_mode(),
        TrackpadCursorLocatorMode::BeaconAndHalo
    );
    assert!(app.cursor_beacon_state.is_some());

    app.open_settings_at_nav(&qh, SettingsNavTarget::EdgeGestures, true);
    let click_setting_rect = |app: &mut AppState, rect: (f64, f64, f64, f64)| {
        let win = &app.settings_state.as_ref().unwrap().window;
        let cx = win.pos.active_x as f64 + rect.0 + rect.2 * 0.5;
        let cy = win.pos.active_y as f64 + rect.1 + rect.3 * 0.5;
        let mut ev = finger(win, cx, cy);
        send(app, ev);
        ev.kind = GG_EV_MOUSE_UP;
        send(app, ev);
    };

    // 1. 切换为「仅聚拢特效」-> 播放聚拢预览，且动画结束后不常驻停泊环，配置实时落盘
    let beacon_only_rect = app.settings_state.as_ref().unwrap().layout.tp_locator_beacon_btn;
    click_setting_rect(&mut app, beacon_only_rect);
    assert_eq!(
        app.config.trackpad.locator_mode(),
        TrackpadCursorLocatorMode::BeaconOnly
    );
    assert_eq!(
        app.settings_state
            .as_ref()
            .unwrap()
            .view
            .trackpad
            .locator_mode(),
        TrackpadCursorLocatorMode::BeaconOnly
    );
    {
        let cb = app.cursor_beacon_state.as_ref().unwrap();
        assert_eq!(cb.visual.beacon_progress, Some(0.0));
        assert!(!cb.visual.show_halo);
    }
    app.tick_cursor_beacon_timers(
        Instant::now() + Duration::from_millis(CURSOR_BEACON_DURATION_MS + 20),
    );
    assert!(
        !app.cursor_beacon_state.as_ref().unwrap().visual.is_visible(),
        "BeaconOnly mode must hide completely once 240ms convergence finishes"
    );
    let saved_beacon_cfg: AppConfig =
        toml::from_str(&std::fs::read_to_string(&tmp_cfg).unwrap()).unwrap();
    assert_eq!(
        saved_beacon_cfg.trackpad.locator_mode(),
        TrackpadCursorLocatorMode::BeaconOnly
    );

    // 2. 切换为「已关闭」-> 立即销毁定位浮窗
    let off_rect = app.settings_state.as_ref().unwrap().layout.tp_locator_off_btn;
    click_setting_rect(&mut app, off_rect);
    assert_eq!(
        app.config.trackpad.locator_mode(),
        TrackpadCursorLocatorMode::Off
    );
    assert!(app.cursor_beacon_state.is_none());
    let saved_off_cfg: AppConfig =
        toml::from_str(&std::fs::read_to_string(&tmp_cfg).unwrap()).unwrap();
    assert_eq!(
        saved_off_cfg.trackpad.locator_mode(),
        TrackpadCursorLocatorMode::Off
    );

    // 3. 切回「聚拢+停泊环」-> 立即恢复定位浮窗与停泊环；收起触控板后自动清理浮窗
    let full_rect = app.settings_state.as_ref().unwrap().layout.tp_locator_full_btn;
    click_setting_rect(&mut app, full_rect);
    assert_eq!(
        app.config.trackpad.locator_mode(),
        TrackpadCursorLocatorMode::BeaconAndHalo
    );
    assert!(app.cursor_beacon_state.as_ref().unwrap().visual.show_halo);

    app.collapse_all_panels();
    assert!(
        app.cursor_beacon_state.is_none(),
        "collapsing trackpad must immediately destroy cursor beacon overlay"
    );

    let _ = std::fs::remove_file(&tmp_cfg);
}
