#import <AppKit/AppKit.h>
#import <ApplicationServices/ApplicationServices.h>
#import <CoreGraphics/CoreGraphics.h>
#import <Foundation/Foundation.h>
#import <IOKit/hidsystem/IOLLEvent.h>
#import <QuartzCore/QuartzCore.h>
#include <dispatch/dispatch.h>
#include <signal.h>
#include <stdbool.h>
#include <stdint.h>

typedef struct {
    uint32_t kind;
    uint32_t role;
    uint64_t win_id;
    double global_x;
    double global_y;
    double local_x;
    double local_y;
    double delta_x;
    double delta_y;
    uint32_t width;
    uint32_t height;
    int32_t scale;
    uint8_t flags; // bit0: is_tablet_or_touch / phase_ended
} GgMacRawEvent;

enum {
    GG_EV_MOUSE_DOWN = 1,
    GG_EV_MOUSE_DRAGGED = 2,
    GG_EV_MOUSE_UP = 3,
    GG_EV_MOUSE_MOVED = 4,
    GG_EV_SCROLL_WHEEL = 5,
    GG_EV_EXTERNAL_MOUSE_DOWN = 6,
    GG_EV_SCREEN_CHANGED = 7,
    GG_EV_RIGHT_MOUSE_DOWN = 8,
    GG_EV_TRAY_TOGGLE_PANEL = 9,
    GG_EV_TRAY_OPEN_SETTINGS = 10,
    GG_EV_TRAY_OPEN_AGENT_CONFIG = 11,
    GG_EV_TRAY_RESET_POS = 12,
};

extern void gg_rust_push_macos_event(GgMacRawEvent ev);
extern void gg_rust_request_stop(void);

static double gg_primary_screen_height(void) {
    NSArray<NSScreen *> *screens = [NSScreen screens];
    if (screens.count > 0) {
        return screens.firstObject.frame.size.height;
    }
    return 1080.0;
}

static void gg_post_wakeup_event(void) {
    NSEvent *ev = [NSEvent otherEventWithType:NSEventTypeApplicationDefined
                                     location:NSMakePoint(0, 0)
                                modifierFlags:0
                                    timestamp:0
                                 windowNumber:0
                                      context:nil
                                      subtype:0
                                        data1:0
                                        data2:0];
    if (ev != nil) {
        [NSApp postEvent:ev atStart:YES];
    }
}

@interface GGPanel : NSPanel
@end

@implementation GGPanel
- (BOOL)canBecomeKeyWindow {
    return NO;
}
- (BOOL)canBecomeMainWindow {
    return NO;
}
- (BOOL)acceptsFirstResponder {
    return YES;
}
@end

@interface GGView : NSView
@property(nonatomic, assign) uint32_t role;
@property(nonatomic, assign) uint64_t winId;
@end

static void gg_fill_mouse_coords(NSView *view, NSEvent *event, GgMacRawEvent *out_ev) {
    NSWindow *win = view.window;
    if (!win) {
        return;
    }
    NSRect winFrame = win.frame;
    NSPoint locInWin = event.locationInWindow;
    NSPoint screenCocoa = [win convertPointToScreen:locInWin];
    double h0 = gg_primary_screen_height();

    out_ev->global_x = screenCocoa.x;
    out_ev->global_y = h0 - screenCocoa.y;
    out_ev->local_x = locInWin.x;
    out_ev->local_y = winFrame.size.height - locInWin.y;
}

static uint8_t gg_event_is_touch_or_tablet(NSEvent *event) {
    NSEventSubtype sub = event.subtype;
    if (sub == NSEventSubtypeTabletPoint || sub == NSEventSubtypeTabletProximity ||
        sub == NSEventSubtypeTouch) {
        return 1;
    }
    return 0;
}

@implementation GGView {
    NSTrackingArea *_trackingArea;
}

- (BOOL)acceptsFirstMouse:(NSEvent *)event {
    (void)event;
    return YES;
}

- (BOOL)mouseDownCanMoveWindow {
    return NO;
}

- (void)updateTrackingAreas {
    [super updateTrackingAreas];
    if (_trackingArea != nil) {
        [self removeTrackingArea:_trackingArea];
        _trackingArea = nil;
    }
    NSTrackingAreaOptions opts = NSTrackingMouseMoved | NSTrackingMouseEnteredAndExited |
                                 NSTrackingActiveAlways | NSTrackingInVisibleRect;
    _trackingArea = [[NSTrackingArea alloc] initWithRect:NSZeroRect
                                                 options:opts
                                                   owner:self
                                                userInfo:nil];
    [self addTrackingArea:_trackingArea];
}

- (void)mouseDown:(NSEvent *)event {
    GgMacRawEvent ev = {0};
    ev.kind = GG_EV_MOUSE_DOWN;
    ev.role = self.role;
    ev.win_id = self.winId;
    ev.flags = gg_event_is_touch_or_tablet(event);
    gg_fill_mouse_coords(self, event, &ev);
    gg_rust_push_macos_event(ev);
}

- (void)mouseDragged:(NSEvent *)event {
    GgMacRawEvent ev = {0};
    ev.kind = GG_EV_MOUSE_DRAGGED;
    ev.role = self.role;
    ev.win_id = self.winId;
    ev.delta_x = event.deltaX;
    ev.delta_y = event.deltaY;
    ev.flags = gg_event_is_touch_or_tablet(event);
    gg_fill_mouse_coords(self, event, &ev);
    gg_rust_push_macos_event(ev);
}

- (void)mouseUp:(NSEvent *)event {
    GgMacRawEvent ev = {0};
    ev.kind = GG_EV_MOUSE_UP;
    ev.role = self.role;
    ev.win_id = self.winId;
    ev.flags = gg_event_is_touch_or_tablet(event);
    gg_fill_mouse_coords(self, event, &ev);
    gg_rust_push_macos_event(ev);
}

- (void)mouseMoved:(NSEvent *)event {
    GgMacRawEvent ev = {0};
    ev.kind = GG_EV_MOUSE_MOVED;
    ev.role = self.role;
    ev.win_id = self.winId;
    gg_fill_mouse_coords(self, event, &ev);
    gg_rust_push_macos_event(ev);
}

- (void)rightMouseDown:(NSEvent *)event {
    GgMacRawEvent ev = {0};
    ev.kind = GG_EV_RIGHT_MOUSE_DOWN;
    ev.role = self.role;
    ev.win_id = self.winId;
    gg_fill_mouse_coords(self, event, &ev);
    gg_rust_push_macos_event(ev);
}

- (void)scrollWheel:(NSEvent *)event {
    GgMacRawEvent ev = {0};
    ev.kind = GG_EV_SCROLL_WHEEL;
    ev.role = self.role;
    ev.win_id = self.winId;
    gg_fill_mouse_coords(self, event, &ev);
    if (event.hasPreciseScrollingDeltas) {
        ev.delta_x = event.scrollingDeltaX;
        ev.delta_y = event.scrollingDeltaY;
    } else {
        ev.delta_x = event.scrollingDeltaX * 12.0;
        ev.delta_y = event.scrollingDeltaY * 12.0;
    }
    NSEventPhase ph = event.phase;
    NSEventPhase mph = event.momentumPhase;
    if (ph == NSEventPhaseEnded || ph == NSEventPhaseCancelled || mph == NSEventPhaseEnded ||
        mph == NSEventPhaseCancelled) {
        ev.flags = 1;
    }
    gg_rust_push_macos_event(ev);
}

@end

static id g_global_mouse_monitor = nil;
static id g_screen_observer = nil;
static dispatch_source_t g_sigint_source = nil;
static dispatch_source_t g_sigterm_source = nil;
static CGEventSourceRef g_event_source = NULL;
static NSStatusItem *g_status_item = nil;

@interface GGTrayTarget : NSObject
- (void)onTogglePanel:(id)sender;
- (void)onOpenSettings:(id)sender;
- (void)onOpenAgentConfig:(id)sender;
- (void)onResetPos:(id)sender;
- (void)onQuit:(id)sender;
@end

@implementation GGTrayTarget
- (void)onTogglePanel:(id)sender {
    (void)sender;
    GgMacRawEvent ev = {0};
    ev.kind = GG_EV_TRAY_TOGGLE_PANEL;
    gg_rust_push_macos_event(ev);
    gg_post_wakeup_event();
}
- (void)onOpenSettings:(id)sender {
    (void)sender;
    GgMacRawEvent ev = {0};
    ev.kind = GG_EV_TRAY_OPEN_SETTINGS;
    gg_rust_push_macos_event(ev);
    gg_post_wakeup_event();
}
- (void)onOpenAgentConfig:(id)sender {
    (void)sender;
    GgMacRawEvent ev = {0};
    ev.kind = GG_EV_TRAY_OPEN_AGENT_CONFIG;
    gg_rust_push_macos_event(ev);
    gg_post_wakeup_event();
}
- (void)onResetPos:(id)sender {
    (void)sender;
    GgMacRawEvent ev = {0};
    ev.kind = GG_EV_TRAY_RESET_POS;
    gg_rust_push_macos_event(ev);
    gg_post_wakeup_event();
}
- (void)onQuit:(id)sender {
    (void)sender;
    gg_rust_request_stop();
    gg_post_wakeup_event();
}
@end

static GGTrayTarget *g_tray_target = nil;

static NSImage *gg_create_status_bar_icon(void) {
    NSImage *img = [NSImage imageWithSize:NSMakeSize(18.0, 18.0)
                                  flipped:NO
                           drawingHandler:^BOOL(NSRect dstRect) {
                               (void)dstRect;
                               [[NSColor blackColor] setStroke];
                               [[NSColor blackColor] setFill];

                               // 外环悬浮球轮廓
                               NSBezierPath *ring =
                                   [NSBezierPath bezierPathWithOvalInRect:NSMakeRect(2.0, 2.0, 14.0, 14.0)];
                               ring.lineWidth = 1.5;
                               [ring stroke];

                               // 中心实心圆核
                               NSBezierPath *core =
                                   [NSBezierPath bezierPathWithOvalInRect:NSMakeRect(6.2, 6.2, 5.6, 5.6)];
                               [core fill];
                               return YES;
                           }];
    [img setTemplate:YES];
    return img;
}

static void gg_setup_status_bar_item(void) {
    if (g_status_item != nil) return;
    g_tray_target = [[GGTrayTarget alloc] init];
    g_status_item = [[NSStatusBar systemStatusBar] statusItemWithLength:NSSquareStatusItemLength];
    if (g_status_item.button != nil) {
        g_status_item.button.image = gg_create_status_bar_icon();
        g_status_item.button.toolTip = @"GestureGear";
    }

    NSMenu *menu = [[NSMenu alloc] initWithTitle:@"GestureGear"];

    NSMenuItem *toggleItem = [[NSMenuItem alloc] initWithTitle:@"展开 / 收起面板"
                                                        action:@selector(onTogglePanel:)
                                                 keyEquivalent:@""];
    toggleItem.target = g_tray_target;
    [menu addItem:toggleItem];

    NSMenuItem *settingsItem = [[NSMenuItem alloc] initWithTitle:@"统一设置…"
                                                          action:@selector(onOpenSettings:)
                                                   keyEquivalent:@","];
    settingsItem.target = g_tray_target;
    [menu addItem:settingsItem];

    NSMenuItem *agentCfgItem = [[NSMenuItem alloc] initWithTitle:@"Agent 键盘布局配置…"
                                                          action:@selector(onOpenAgentConfig:)
                                                   keyEquivalent:@""];
    agentCfgItem.target = g_tray_target;
    [menu addItem:agentCfgItem];

    [menu addItem:[NSMenuItem separatorItem]];

    NSMenuItem *resetItem = [[NSMenuItem alloc] initWithTitle:@"重置所有面板位置"
                                                       action:@selector(onResetPos:)
                                                keyEquivalent:@""];
    resetItem.target = g_tray_target;
    [menu addItem:resetItem];

    [menu addItem:[NSMenuItem separatorItem]];

    NSMenuItem *quitItem = [[NSMenuItem alloc] initWithTitle:@"退出 GestureGear"
                                                      action:@selector(onQuit:)
                                               keyEquivalent:@"q"];
    quitItem.target = g_tray_target;
    [menu addItem:quitItem];

    g_status_item.menu = menu;
}

static CGEventSourceRef gg_get_event_source(void) {
    if (g_event_source == NULL) {
        g_event_source = CGEventSourceCreate(kCGEventSourceStateHIDSystemState);
        if (g_event_source != NULL) {
            CGEventSourceSetLocalEventsSuppressionInterval(g_event_source, 0.0);
        }
    }
    return g_event_source;
}

void gg_macos_get_screen_info(uint32_t *out_w, uint32_t *out_h, int32_t *out_scale) {
    @autoreleasepool {
        NSArray<NSScreen *> *screens = [NSScreen screens];
        NSScreen *primary = screens.firstObject ?: [NSScreen mainScreen];
        if (primary != nil) {
            NSRect f = primary.frame;
            CGFloat sc = primary.backingScaleFactor;
            if (out_w) *out_w = (uint32_t)(f.size.width > 320 ? f.size.width : 1440);
            if (out_h) *out_h = (uint32_t)(f.size.height > 240 ? f.size.height : 900);
            if (out_scale) {
                int32_t s = (int32_t)llround(sc);
                *out_scale = s >= 1 ? s : 2;
            }
        } else {
            if (out_w) *out_w = 1440;
            if (out_h) *out_h = 900;
            if (out_scale) *out_scale = 2;
        }
    }
}

bool gg_macos_check_accessibility(bool prompt) {
    @autoreleasepool {
        NSDictionary *opts = @{(__bridge NSString *)kAXTrustedCheckOptionPrompt : @(prompt)};
        return AXIsProcessTrustedWithOptions((__bridge CFDictionaryRef)opts);
    }
}

void gg_macos_init(void) {
    @autoreleasepool {
        [NSApplication sharedApplication];
        [NSApp setActivationPolicy:NSApplicationActivationPolicyAccessory];
        [NSApp finishLaunching];
        gg_setup_status_bar_item();

        // 使用 GCD 监听 SIGINT / SIGTERM，确保空闲休眠中的 CFRunLoop 立即被唤醒并执行清理
        signal(SIGINT, SIG_IGN);
        signal(SIGTERM, SIG_IGN);
        g_sigint_source =
            dispatch_source_create(DISPATCH_SOURCE_TYPE_SIGNAL, SIGINT, 0, dispatch_get_main_queue());
        dispatch_source_set_event_handler(g_sigint_source, ^{
            gg_rust_request_stop();
            gg_post_wakeup_event();
        });
        dispatch_resume(g_sigint_source);

        g_sigterm_source = dispatch_source_create(
            DISPATCH_SOURCE_TYPE_SIGNAL, SIGTERM, 0, dispatch_get_main_queue());
        dispatch_source_set_event_handler(g_sigterm_source, ^{
            gg_rust_request_stop();
            gg_post_wakeup_event();
        });
        dispatch_resume(g_sigterm_source);

        // 监听外部应用点击：用于记录虚拟触控板/右键的目标坐标，以及点击外部空白处自动收起粘滞轮盘
        NSEventMask extMask = NSEventMaskLeftMouseDown | NSEventMaskRightMouseDown;
        g_global_mouse_monitor = [NSEvent
            addGlobalMonitorForEventsMatchingMask:extMask
                                          handler:^(NSEvent *event) {
                                              (void)event;
                                              NSPoint loc = [NSEvent mouseLocation];
                                              double h0 = gg_primary_screen_height();
                                              GgMacRawEvent ev = {0};
                                              ev.kind = GG_EV_EXTERNAL_MOUSE_DOWN;
                                              ev.global_x = loc.x;
                                              ev.global_y = h0 - loc.y;
                                              gg_rust_push_macos_event(ev);
                                              gg_post_wakeup_event();
                                          }];

        g_screen_observer = [[NSNotificationCenter defaultCenter]
            addObserverForName:NSApplicationDidChangeScreenParametersNotification
                        object:nil
                         queue:[NSOperationQueue mainQueue]
                    usingBlock:^(NSNotification *note) {
                        (void)note;
                        uint32_t sw = 1440, sh = 900;
                        int32_t sc = 2;
                        gg_macos_get_screen_info(&sw, &sh, &sc);
                        GgMacRawEvent ev = {0};
                        ev.kind = GG_EV_SCREEN_CHANGED;
                        ev.width = sw;
                        ev.height = sh;
                        ev.scale = sc;
                        gg_rust_push_macos_event(ev);
                    }];
    }
}

void gg_macos_wait_events(int32_t timeout_ms) {
    @autoreleasepool {
        NSDate *until = nil;
        if (timeout_ms < 0) {
            until = [NSDate distantFuture];
        } else if (timeout_ms == 0) {
            until = [NSDate distantPast];
        } else {
            until = [NSDate dateWithTimeIntervalSinceNow:((double)timeout_ms) / 1000.0];
        }
        NSEvent *ev = [NSApp nextEventMatchingMask:NSEventMaskAny
                                         untilDate:until
                                            inMode:NSDefaultRunLoopMode
                                           dequeue:YES];
        if (ev != nil) {
            if (ev.type != NSEventTypeApplicationDefined) {
                [NSApp sendEvent:ev];
                [NSApp updateWindows];
            }
        }
    }
}

bool gg_macos_pump_pending_event(void) {
    @autoreleasepool {
        NSEvent *ev = [NSApp nextEventMatchingMask:NSEventMaskAny
                                         untilDate:[NSDate distantPast]
                                            inMode:NSDefaultRunLoopMode
                                           dequeue:YES];
        if (ev != nil) {
            if (ev.type != NSEventTypeApplicationDefined) {
                [NSApp sendEvent:ev];
            }
            return true;
        }
        return false;
    }
}

void *gg_macos_window_create(uint32_t role, uint64_t win_id, int32_t x, int32_t y, uint32_t w,
                             uint32_t h) {
    @autoreleasepool {
        double h0 = gg_primary_screen_height();
        double cocoa_x = (double)x;
        double cocoa_y = h0 - (double)y - (double)h;
        NSRect rect = NSMakeRect(cocoa_x, cocoa_y, (double)w, (double)h);

        NSWindowStyleMask mask = NSWindowStyleMaskBorderless | NSWindowStyleMaskNonactivatingPanel;
        GGPanel *panel = [[GGPanel alloc] initWithContentRect:rect
                                                    styleMask:mask
                                                      backing:NSBackingStoreBuffered
                                                        defer:NO];
        [panel setReleasedWhenClosed:NO];
        [panel setFloatingPanel:YES];
        [panel setBecomesKeyOnlyIfNeeded:YES];
        [panel setHidesOnDeactivate:NO];
        [panel setOpaque:NO];
        [panel setBackgroundColor:[NSColor clearColor]];
        [panel setHasShadow:NO];
        [panel setLevel:NSPopUpMenuWindowLevel];
        [panel setCollectionBehavior:(NSWindowCollectionBehaviorCanJoinAllSpaces |
                                      NSWindowCollectionBehaviorFullScreenAuxiliary |
                                      NSWindowCollectionBehaviorStationary |
                                      NSWindowCollectionBehaviorIgnoresCycle)];
        [panel setAcceptsMouseMovedEvents:YES];
        [panel setMovable:NO];

        GGView *view = [[GGView alloc] initWithFrame:NSMakeRect(0, 0, (double)w, (double)h)];
        view.role = role;
        view.winId = win_id;
        [view setWantsLayer:YES];
        view.layer.opaque = NO;
        view.layer.backgroundColor = CGColorGetConstantColor(kCGColorClear);
        view.layer.contentsGravity = kCAGravityResize;

        [panel setContentView:view];
        [panel orderFrontRegardless];

        return (__bridge_retained void *)panel;
    }
}

void gg_macos_window_set_rect(void *handle, int32_t x, int32_t y, uint32_t w, uint32_t h) {
    if (!handle) return;
    @autoreleasepool {
        GGPanel *panel = (__bridge GGPanel *)handle;
        double h0 = gg_primary_screen_height();
        double cocoa_x = (double)x;
        double cocoa_y = h0 - (double)y - (double)h;
        NSRect rect = NSMakeRect(cocoa_x, cocoa_y, (double)w, (double)h);
        [CATransaction begin];
        [CATransaction setDisableActions:YES];
        [panel setFrame:rect display:NO];
        [CATransaction commit];
    }
}

void gg_macos_window_set_ignores_mouse(void *handle, bool ignores) {
    if (!handle) return;
    @autoreleasepool {
        GGPanel *panel = (__bridge GGPanel *)handle;
        [panel setIgnoresMouseEvents:ignores ? YES : NO];
    }
}

void gg_macos_window_present_rgba(void *handle, const uint8_t *rgba_ptr, uint32_t phys_w,
                                  uint32_t phys_h, int32_t scale) {
    if (!handle || !rgba_ptr || phys_w == 0 || phys_h == 0) return;
    @autoreleasepool {
        GGPanel *panel = (__bridge GGPanel *)handle;
        NSView *view = panel.contentView;
        if (!view || !view.layer) return;

        CGColorSpaceRef cs = CGColorSpaceCreateDeviceRGB();
        if (!cs) return;

        CGBitmapInfo info =
            (CGBitmapInfo)kCGImageAlphaPremultipliedLast | (CGBitmapInfo)kCGBitmapByteOrder32Big;
        CGContextRef ctx =
            CGBitmapContextCreate((void *)rgba_ptr, phys_w, phys_h, 8, (size_t)phys_w * 4, cs, info);
        CGColorSpaceRelease(cs);
        if (!ctx) return;

        CGImageRef img = CGBitmapContextCreateImage(ctx);
        CGContextRelease(ctx);
        if (!img) return;

        [CATransaction begin];
        [CATransaction setDisableActions:YES];
        view.layer.contentsScale = (CGFloat)(scale >= 1 ? scale : 1);
        view.layer.contents = (__bridge id)img;
        [CATransaction commit];

        CGImageRelease(img);
        [panel invalidateShadow];
    }
}

void gg_macos_window_destroy(void *handle) {
    if (!handle) return;
    @autoreleasepool {
        GGPanel *panel = (__bridge_transfer GGPanel *)handle;
        [panel setIgnoresMouseEvents:YES];
        [panel orderOut:nil];
        [panel close];
    }
}

void gg_macos_get_cursor_pos(double *out_x, double *out_y) {
    @autoreleasepool {
        CGEventRef ev = CGEventCreate(NULL);
        if (ev != NULL) {
            CGPoint pt = CGEventGetLocation(ev);
            CFRelease(ev);
            if (out_x) *out_x = pt.x;
            if (out_y) *out_y = pt.y;
        } else {
            if (out_x) *out_x = 400.0;
            if (out_y) *out_y = 300.0;
        }
    }
}

static CGPoint gg_clamp_to_displays(double x, double y) {
    NSArray<NSScreen *> *screens = [NSScreen screens];
    if (screens.count == 0) {
        return CGPointMake(x, y);
    }
    double h0 = gg_primary_screen_height();
    double min_x = 1e9, min_y = 1e9, max_x = -1e9, max_y = -1e9;
    for (NSScreen *s in screens) {
        NSRect f = s.frame;
        double sx0 = f.origin.x;
        double sy0 = h0 - (f.origin.y + f.size.height);
        double sx1 = sx0 + f.size.width - 1.0;
        double sy1 = sy0 + f.size.height - 1.0;
        if (sx0 < min_x) min_x = sx0;
        if (sy0 < min_y) min_y = sy0;
        if (sx1 > max_x) max_x = sx1;
        if (sy1 > max_y) max_y = sy1;
    }
    double cx = x < min_x ? min_x : (x > max_x ? max_x : x);
    double cy = y < min_y ? min_y : (y > max_y ? max_y : y);
    return CGPointMake(cx, cy);
}

void gg_macos_set_mouse_associated(bool associated) {
    CGAssociateMouseAndMouseCursorPosition(associated ? true : false);
    CGDisplayShowCursor(kCGDirectMainDisplay);
}

void gg_macos_warp_cursor(double x, double y) {
    CGPoint pt = gg_clamp_to_displays(x, y);
    CGWarpMouseCursorPosition(pt);
    CGDisplayShowCursor(kCGDirectMainDisplay);
}

void gg_macos_move_mouse(double *inout_x, double *inout_y, bool left_down) {
    if (!inout_x || !inout_y) return;
    CGPoint pt = gg_clamp_to_displays(*inout_x, *inout_y);
    *inout_x = pt.x;
    *inout_y = pt.y;

    CGEventType evType = left_down ? kCGEventLeftMouseDragged : kCGEventMouseMoved;
    CGEventRef ev = CGEventCreateMouseEvent(gg_get_event_source(), evType, pt, kCGMouseButtonLeft);
    if (ev != NULL) {
        CGEventPost(kCGHIDEventTap, ev);
        CFRelease(ev);
    }
}

void gg_macos_mouse_button(double x, double y, uint32_t btn, bool pressed, int64_t click_state) {
    CGPoint pt = gg_clamp_to_displays(x, y);
    CGEventType evType;
    CGMouseButton cgBtn;
    if (btn == 1) {
        evType = pressed ? kCGEventRightMouseDown : kCGEventRightMouseUp;
        cgBtn = kCGMouseButtonRight;
    } else if (btn == 2) {
        evType = pressed ? kCGEventOtherMouseDown : kCGEventOtherMouseUp;
        cgBtn = kCGMouseButtonCenter;
    } else {
        evType = pressed ? kCGEventLeftMouseDown : kCGEventLeftMouseUp;
        cgBtn = kCGMouseButtonLeft;
    }
    CGEventRef ev = CGEventCreateMouseEvent(gg_get_event_source(), evType, pt, cgBtn);
    if (ev != NULL) {
        CGEventSetIntegerValueField(ev, kCGMouseEventClickState, click_state > 0 ? click_state : 1);
        CGEventPost(kCGHIDEventTap, ev);
        CFRelease(ev);
    }
}

void gg_macos_scroll_pixel(int32_t wheel_y, int32_t wheel_x) {
    if (wheel_y == 0 && wheel_x == 0) return;
    CGEventRef ev = CGEventCreateScrollWheelEvent(
        gg_get_event_source(), kCGScrollEventUnitPixel, 2, wheel_y, wheel_x);
    if (ev != NULL) {
        CGEventSetIntegerValueField(ev, kCGScrollWheelEventIsContinuous, 1);
        CGEventPost(kCGHIDEventTap, ev);
        CFRelease(ev);
    }
}

void gg_macos_key_event(uint16_t cg_keycode, bool down, bool is_repeat, bool is_modifier,
                        uint64_t cg_flags) {
    CGEventRef ev = CGEventCreateKeyboardEvent(gg_get_event_source(), (CGKeyCode)cg_keycode, down);
    if (ev == NULL) return;

    if (is_modifier) {
        CGEventSetType(ev, kCGEventFlagsChanged);
        CGEventSetFlags(ev, (CGEventFlags)cg_flags);
    } else {
        if (is_repeat && down) {
            CGEventSetIntegerValueField(ev, kCGKeyboardEventAutorepeat, 1);
        }
        CGEventFlags intrinsic = CGEventGetFlags(ev);
        CGEventFlags clearMask = kCGEventFlagMaskShift | kCGEventFlagMaskControl |
                                 kCGEventFlagMaskAlternate | kCGEventFlagMaskCommand |
                                 kCGEventFlagMaskAlphaShift | (CGEventFlags)0x0000FFFFULL;
        CGEventFlags merged = (intrinsic & ~clearMask) | (CGEventFlags)cg_flags;
        CGEventSetFlags(ev, merged);
    }
    CGEventPost(kCGHIDEventTap, ev);
    CFRelease(ev);
}

bool gg_macos_frontmost_is_terminal(void) {
    @autoreleasepool {
        NSRunningApplication *app = [[NSWorkspace sharedWorkspace] frontmostApplication];
        if (app == nil) return false;
        NSString *bid = app.bundleIdentifier.lowercaseString ?: @"";
        NSString *name = app.localizedName.lowercaseString ?: @"";

        NSArray<NSString *> *termIds = @[
            @"com.apple.terminal",
            @"com.googlecode.iterm2",
            @"com.mitchellh.ghostty",
            @"net.kovidgoyal.kitty",
            @"com.github.wez.wezterm",
            @"org.wezfurlong.wezterm",
            @"org.alacritty",
            @"io.alacritty",
            @"dev.warp.warp-stable",
            @"dev.warp.warp",
            @"co.zeit.hyper",
            @"com.raphaelamorim.rio",
            @"org.tabby",
            @"com.termius-dmg.mac",
        ];
        for (NSString *t in termIds) {
            if ([bid isEqualToString:t]) {
                return true;
            }
        }
        NSArray<NSString *> *termNames =
            @[ @"terminal", @"iterm", @"iterm2", @"ghostty", @"kitty", @"wezterm", @"alacritty", @"warp", @"rio" ];
        for (NSString *n in termNames) {
            if ([name isEqualToString:n]) {
                return true;
            }
        }
        return false;
    }
}

bool gg_macos_get_frontmost_window_center(double *out_x, double *out_y) {
    @autoreleasepool {
        NSRunningApplication *app = [[NSWorkspace sharedWorkspace] frontmostApplication];
        if (app == nil) return false;
        pid_t targetPid = app.processIdentifier;
        pid_t selfPid = [[NSProcessInfo processInfo] processIdentifier];
        if (targetPid <= 0 || targetPid == selfPid) return false;

        CFArrayRef list = CGWindowListCopyWindowInfo(
            kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements, kCGNullWindowID);
        if (list == NULL) return false;

        bool found = false;
        CFIndex count = CFArrayGetCount(list);
        for (CFIndex i = 0; i < count; i++) {
            NSDictionary *info = (__bridge NSDictionary *)CFArrayGetValueAtIndex(list, i);
            NSNumber *ownerPid = info[(__bridge NSString *)kCGWindowOwnerPID];
            NSNumber *layer = info[(__bridge NSString *)kCGWindowLayer];
            if (ownerPid.intValue == targetPid && layer.intValue == 0) {
                NSDictionary *boundsDict = info[(__bridge NSString *)kCGWindowBounds];
                CGRect rect = CGRectZero;
                if (boundsDict != nil &&
                    CGRectMakeWithDictionaryRepresentation((__bridge CFDictionaryRef)boundsDict, &rect) &&
                    rect.size.width > 40.0 && rect.size.height > 40.0) {
                    if (out_x) *out_x = rect.origin.x + rect.size.width * 0.5;
                    if (out_y) *out_y = rect.origin.y + rect.size.height * 0.5;
                    found = true;
                    break;
                }
            }
        }
        CFRelease(list);
        return found;
    }
}

bool gg_macos_close_frontmost_window(void) {
    @autoreleasepool {
        NSRunningApplication *app = [[NSWorkspace sharedWorkspace] frontmostApplication];
        if (app == nil) return false;
        pid_t pid = app.processIdentifier;
        if (pid <= 0) return false;

        AXUIElementRef axApp = AXUIElementCreateApplication(pid);
        if (axApp == NULL) return false;

        CFTypeRef axWin = NULL;
        AXError err = AXUIElementCopyAttributeValue(axApp, kAXFocusedWindowAttribute, &axWin);
        CFRelease(axApp);
        if (err != kAXErrorSuccess || axWin == NULL) {
            return false;
        }

        CFTypeRef closeBtn = NULL;
        err = AXUIElementCopyAttributeValue((AXUIElementRef)axWin, kAXCloseButtonAttribute, &closeBtn);
        CFRelease(axWin);
        if (err != kAXErrorSuccess || closeBtn == NULL) {
            return false;
        }

        AXError pressErr = AXUIElementPerformAction((AXUIElementRef)closeBtn, kAXPressAction);
        CFRelease(closeBtn);
        return pressErr == kAXErrorSuccess;
    }
}

void *gg_macos_clipboard_snapshot(void) {
    @autoreleasepool {
        NSPasteboard *pb = [NSPasteboard generalPasteboard];
        NSArray<NSPasteboardItem *> *items = pb.pasteboardItems;
        if (items == nil || items.count == 0) {
            return NULL;
        }
        NSMutableArray<NSDictionary<NSString *, NSData *> *> *saved =
            [NSMutableArray arrayWithCapacity:items.count];
        size_t totalBytes = 0;
        const size_t maxBytes = 2 * 1024 * 1024;

        for (NSPasteboardItem *item in items) {
            NSMutableDictionary<NSString *, NSData *> *dict = [NSMutableDictionary dictionary];
            for (NSPasteboardType type in item.types) {
                NSData *data = [item dataForType:type];
                if (data != nil && (totalBytes + data.length) <= maxBytes) {
                    dict[type] = [data copy];
                    totalBytes += data.length;
                }
            }
            if (dict.count > 0) {
                [saved addObject:dict];
            }
        }
        if (saved.count == 0) {
            return NULL;
        }
        return (__bridge_retained void *)saved;
    }
}

int64_t gg_macos_clipboard_set_utf8(const uint8_t *utf8_ptr, size_t utf8_len) {
    if (!utf8_ptr) return -1;
    @autoreleasepool {
        NSString *str = [[NSString alloc] initWithBytes:utf8_ptr
                                                 length:utf8_len
                                               encoding:NSUTF8StringEncoding];
        if (str == nil) return -1;
        NSPasteboard *pb = [NSPasteboard generalPasteboard];
        [pb clearContents];
        BOOL ok = [pb setString:str forType:NSPasteboardTypeString];
        if (!ok) return -1;
        return (int64_t)pb.changeCount;
    }
}

void gg_macos_clipboard_schedule_restore(void *snapshot_handle, int64_t expected_change_count,
                                         uint64_t delay_ms) {
    if (!snapshot_handle) return;
    @autoreleasepool {
        NSArray<NSDictionary<NSString *, NSData *> *> *saved =
            (__bridge_transfer NSArray<NSDictionary<NSString *, NSData *> *> *)snapshot_handle;
        dispatch_time_t when =
            dispatch_time(DISPATCH_TIME_NOW, (int64_t)(delay_ms * NSEC_PER_MSEC));
        dispatch_after(when, dispatch_get_main_queue(), ^{
            @autoreleasepool {
                NSPasteboard *pb = [NSPasteboard generalPasteboard];
                if (expected_change_count >= 0 && (int64_t)pb.changeCount != expected_change_count) {
                    return;
                }
                NSMutableArray<NSPasteboardItem *> *restoreItems =
                    [NSMutableArray arrayWithCapacity:saved.count];
                for (NSDictionary<NSString *, NSData *> *dict in saved) {
                    NSPasteboardItem *item = [[NSPasteboardItem alloc] init];
                    for (NSString *type in dict) {
                        [item setData:dict[type] forType:type];
                    }
                    [restoreItems addObject:item];
                }
                if (restoreItems.count > 0) {
                    [pb clearContents];
                    [pb writeObjects:restoreItems];
                }
            }
        });
    }
}

void gg_macos_clipboard_free_snapshot(void *snapshot_handle) {
    if (!snapshot_handle) return;
    @autoreleasepool {
        NSArray *saved = (__bridge_transfer NSArray *)snapshot_handle;
        (void)saved;
    }
}
