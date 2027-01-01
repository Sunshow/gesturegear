use super::*;
use crate::macos::{
    GgMacRawEvent, PlatformConn, PlatformQh, GG_DIRECT_TOUCH, GG_EV_KEYBOARD_BOUNDS,
    GG_EV_MOUSE_DOWN, GG_EV_MOUSE_DRAGGED, GG_EV_MOUSE_UP, GG_EV_SCREEN_CHANGED,
    GG_EV_TOUCH_CANCEL,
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
    GgMacRawEvent {
        kind: GG_EV_MOUSE_DOWN,
        role: w.role as u32,
        win_id: w.win_id,
        global_x: x,
        global_y: y,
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
    assert!(matches!(
        app.mac_pointer_grab,
        Some(MacPointerGrab::Standard {
            role: SurfaceRole::Trackpad,
            ..
        })
    ));
    ev.kind = GG_EV_MOUSE_DRAGGED;
    ev.global_x += 12.0;
    ev.global_y -= 25.0;
    send(&mut app, ev);
    assert_eq!(app.input_engine.target_cursor, (724.0, 350.0));
    ev.kind = GG_EV_MOUSE_UP;
    send(&mut app, GgMacRawEvent { flags: 0, ..ev });
    send(
        &mut app,
        GgMacRawEvent {
            win_id: ev.win_id + 1,
            ..ev
        },
    );
    assert!(app.mac_pointer_grab.is_some());
    ev.global_y -= 10.0;
    send(&mut app, ev);
    assert_eq!(app.input_engine.target_cursor, (724.0, 330.0));
    assert!(app.mac_pointer_grab.is_none());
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
    assert!(app.mac_pointer_grab.is_none() && app.mac_direct_window.is_none());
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
    assert!(app.mac_pointer_grab.is_none() && app.mac_direct_window.is_none());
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
    let expected = [
        (0x35, 0),
        (0x08, CMD),
        (0x09, CMD),
        (0x15, SHIFT | CMD),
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
        let mut ordinary = keys.iter().filter(|(k, _, _)| !matches!(k, 0x37 | 0x38));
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
