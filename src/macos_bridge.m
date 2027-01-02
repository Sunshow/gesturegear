#import <AppKit/AppKit.h>
#import <ApplicationServices/ApplicationServices.h>
#import <Carbon/Carbon.h>
#import <CoreGraphics/CoreGraphics.h>
#import <Foundation/Foundation.h>
#import <IOKit/hidsystem/IOLLEvent.h>
#import <QuartzCore/QuartzCore.h>
#import <ServiceManagement/ServiceManagement.h>
#include <dispatch/dispatch.h>
#include <dlfcn.h>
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
    int32_t touch_id;
    uint8_t flags; // pointer: bit0 absolute, bit1 direct NSTouch; scroll: bit0 phase ended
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
    GG_EV_CONTEXT_CHANGED = 13,
    GG_EV_TRAY_OPEN_CONTEXT_CONFIG = 14,
    GG_EV_TRAY_CHECK_UPDATE = 15,
    GG_EV_TRAY_TOGGLE_HIDE_BALL = 16,
    GG_EV_TRAY_MISSION_CONTROL = 17,
    GG_EV_KEY_CAPTURED = 18,
    GG_EV_TOUCH_SELECT_FINISHED = 19,
    GG_EV_EDGE_GESTURE_BEGIN = 20,
    GG_EV_EDGE_GESTURE_UPDATE = 21,
    GG_EV_EDGE_GESTURE_HOLD = 22,
    GG_EV_EDGE_GESTURE_END = 23,
    GG_EV_EDGE_GESTURE_CANCEL = 24,
    GG_EV_TRAY_OPEN_EDGE_SETTINGS = 25,
    GG_EV_TOUCH_CANCEL = 26,
    GG_EV_KEYBOARD_BOUNDS = 27,
    GG_EV_FUNCTION_KEYS_CHANGED = 28,
    GG_EV_TRAY_TOGGLE_AUTOSTART = 29,
    GG_EV_CANCEL_DRAG_LOCK = 30,
};

enum {
    GG_EDGE_ROLE_BOTTOM_UP = 1,
    GG_EDGE_ROLE_BOTTOM_HORIZ = 2,
    GG_EDGE_ROLE_FS_WAKE_HINT = 5,
};

static const int64_t GG_PASS_USER_DATA = 0x474750415353LL;

enum {
    GG_WIN_ACT_LEFT_HALF = 1,
    GG_WIN_ACT_RIGHT_HALF = 2,
    GG_WIN_ACT_TOP_HALF = 3,
    GG_WIN_ACT_BOTTOM_HALF = 4,
    GG_WIN_ACT_MAXIMIZE_RESTORE = 5,
    GG_WIN_ACT_CENTER = 6,
    GG_WIN_ACT_FULLSCREEN = 7,
    GG_WIN_ACT_MINIMIZE = 8,
    GG_WIN_ACT_NEXT_DISPLAY = 9,
    GG_WIN_ACT_CLOSE = 10,
};

typedef struct {
    int32_t front_pid;
    uint64_t window_hash;
    uint64_t click_seq;
    uint8_t ax_trusted;
    uint8_t has_window;
    uint8_t hit_window_chrome;
    uint8_t is_finder;
    uint8_t is_desktop_surface;
    uint8_t is_terminal;
    uint8_t is_editable_input;
    uint8_t is_secure_input;
    uint8_t has_selected_text;
    uint8_t clipboard_has_files;
    uint8_t clipboard_has_text;
    uint8_t window_is_maximized;
    uint8_t multiselect_active;
    uint8_t last_click_is_touch;
    uint8_t ax_busy_timeout;
    uint32_t display_count;
    uint32_t selected_file_count;
    double last_click_x;
    double last_click_y;
    uint32_t touch_select_armed;
    uint32_t sel_bounds_valid;
    double sel_start_x;
    double sel_start_y;
    double sel_start_mid_y;
    double sel_end_x;
    double sel_end_y;
    double sel_end_mid_y;
} GgMacContextRaw;

extern void gg_rust_push_macos_event(GgMacRawEvent ev);
extern void gg_rust_request_stop(void);
extern bool gg_rust_is_autostart_enabled(void);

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
@property(nonatomic, assign) BOOL ggDesiredVisible;
@property(nonatomic, assign) BOOL ggDesiredIgnoresMouse;
@property(nonatomic, assign) NSInteger ggDesiredLevel;
@property(nonatomic, assign) uint64_t ggWinId;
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
- (NSRect)constrainFrameRect:(NSRect)frameRect toScreen:(NSScreen *)screen {
    (void)screen;
    return frameRect;
}
@end

static void gg_homebar_direct_mouse_down(NSWindow *win, double gx, double gy, uint8_t isTouch,
                                         CGEventFlags flags);
static void gg_homebar_direct_mouse_dragged(double gx, double gy);
static void gg_homebar_direct_mouse_up(NSWindow *win, double gx, double gy);
static void gg_flush_deferred_context_notify_soon(void);

@interface GGView : NSView
@property(nonatomic, assign) uint32_t role;
@property(nonatomic, assign) uint64_t winId;
@property(nonatomic, strong) CALayer *contact;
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

static uint8_t gg_cgevent_is_touch_or_tablet(CGEventRef event) {
    if (event == NULL) return 0;
    int64_t sub = CGEventGetIntegerValueField(event, kCGMouseEventSubtype);
    if (sub == kCGEventMouseSubtypeTabletPoint || sub == kCGEventMouseSubtypeTabletProximity ||
        sub == 3 /* NSEventSubtypeTouch */) {
        return 1;
    }
    return 0;
}

static bool gg_nsevent_is_synthetic(NSEvent *event) {
    if (event == nil) return false;
    CGEventRef cg = [event CGEvent];
    if (cg == NULL) return false;
    return CGEventGetIntegerValueField(cg, kCGEventSourceUserData) == GG_PASS_USER_DATA;
}

static uint64_t g_suppress_next_view_mouse_up_win_id = 0;

// Only direct fingers belong to this recognizer. Mouse, pen and indirect trackpad
// input keep using GGView. Track concurrent fingers across panels via touch.identity.
static const uint8_t GG_DIRECT_TOUCH = 2;
static const CFAbsoluteTime GG_DIRECT_SYNTH_MOUSE_SUPPRESS_SEC = 0.15;
static NSUInteger g_active_direct_touch_count = 0;
static CFAbsoluteTime g_last_direct_touch_ended_at = 0.0;
static uint32_t g_direct_touch_id_seq = 0;

static int32_t gg_next_direct_touch_id(void) {
    g_direct_touch_id_seq += 1;
    int32_t tid = (int32_t)(g_direct_touch_id_seq & 0x7fffffffU);
    if (tid <= 0) {
        g_direct_touch_id_seq = 1;
        tid = 1;
    }
    return tid;
}

static bool gg_has_active_direct_touch(void) {
    return g_active_direct_touch_count > 0;
}

static bool gg_should_suppress_synthetic_mouse_for_direct_touch(void) {
    if (g_active_direct_touch_count > 0) {
        return true;
    }
    if (g_last_direct_touch_ended_at > 0.0) {
        CFAbsoluteTime elapsed = CFAbsoluteTimeGetCurrent() - g_last_direct_touch_ended_at;
        if (elapsed >= 0.0 && elapsed < GG_DIRECT_SYNTH_MOUSE_SUPPRESS_SEC) {
            return true;
        }
    }
    return false;
}

@interface GGDirectContact : NSObject
@property(nonatomic, assign) int32_t touchId;
@property(nonatomic, assign) GgMacRawEvent lastEvent;
@end

@implementation GGDirectContact
@end

@interface GGDirectTouch : NSGestureRecognizer
- (void)cancelContact;
- (void)cancelContactWithId:(int32_t)touchId;
- (NSUInteger)activeContactCount;
@end

// A direct touch can be consumed by AppKit inside nextEventMatchingMask:.
// The Rust loop may be asleep indefinitely, with no mouse event to wake it.
static void gg_queue_direct_touch(GgMacRawEvent ev) {
    gg_rust_push_macos_event(ev);
    gg_post_wakeup_event();
}

@implementation GGDirectTouch {
    NSMutableDictionary<id<NSObject, NSCopying>, GGDirectContact *> *_contacts;
}

- (NSMutableDictionary<id<NSObject, NSCopying>, GGDirectContact *> *)contactsMap {
    if (_contacts == nil) {
        _contacts = [NSMutableDictionary dictionary];
    }
    return _contacts;
}

- (void)sendTouch:(NSTouch *)touch contact:(GGDirectContact *)contact kind:(uint32_t)kind {
    GGView *view = (GGView *)self.view;
    if (view == nil || contact == nil) return;
    NSPoint local = [touch locationInView:view];
    NSPoint inWin = [view convertPoint:local toView:nil];
    NSPoint screen = view.window ? [view.window convertPointToScreen:inWin] : inWin;
    GgMacRawEvent ev = (GgMacRawEvent){
        .kind = kind,
        .role = view.role,
        .win_id = view.winId,
        .global_x = screen.x,
        .global_y = gg_primary_screen_height() - screen.y,
        .local_x = local.x,
        .local_y = view.bounds.size.height - local.y,
        .touch_id = contact.touchId,
        .flags = GG_DIRECT_TOUCH | 1,
    };
    contact.lastEvent = ev;
    gg_queue_direct_touch(ev);
}

- (BOOL)removeAndFinishIdentity:(id<NSObject, NSCopying>)identity touch:(NSTouch *)touch {
    if (identity == nil || _contacts == nil) return NO;
    GGDirectContact *contact = _contacts[identity];
    if (contact == nil) return NO;
    [_contacts removeObjectForKey:identity];
    if (g_active_direct_touch_count > 0) {
        g_active_direct_touch_count -= 1;
    }
    g_last_direct_touch_ended_at = CFAbsoluteTimeGetCurrent();
    if (touch != nil) {
        [self sendTouch:touch contact:contact kind:GG_EV_MOUSE_UP];
    } else {
        GgMacRawEvent ev = contact.lastEvent;
        ev.kind = GG_EV_TOUCH_CANCEL;
        gg_queue_direct_touch(ev);
    }
    return YES;
}

- (BOOL)cancelAllContactsEmitEvents:(BOOL)emitEvents {
    if (_contacts == nil || _contacts.count == 0) return NO;
    NSArray<GGDirectContact *> *items = [[_contacts allValues]
        sortedArrayUsingComparator:^NSComparisonResult(GGDirectContact *a, GGDirectContact *b) {
            if (a.touchId < b.touchId) return NSOrderedAscending;
            if (a.touchId > b.touchId) return NSOrderedDescending;
            return NSOrderedSame;
        }];
    NSUInteger removed = _contacts.count;
    [_contacts removeAllObjects];
    if (g_active_direct_touch_count >= removed) {
        g_active_direct_touch_count -= removed;
    } else {
        g_active_direct_touch_count = 0;
    }
    g_last_direct_touch_ended_at = CFAbsoluteTimeGetCurrent();
    if (emitEvents) {
        for (GGDirectContact *c in items) {
            GgMacRawEvent ev = c.lastEvent;
            ev.kind = GG_EV_TOUCH_CANCEL;
            gg_queue_direct_touch(ev);
        }
        gg_flush_deferred_context_notify_soon();
    }
    return YES;
}

- (NSUInteger)activeContactCount {
    return _contacts != nil ? _contacts.count : 0;
}

- (void)touchesBeganWithEvent:(NSEvent *)event {
    GGView *view = (GGView *)self.view;
    if (view == nil) return;
    NSMutableDictionary<id<NSObject, NSCopying>, GGDirectContact *> *map = [self contactsMap];
    BOOL wasEmpty = (map.count == 0);
    BOOL handledAny = NO;
    for (NSTouch *touch in [event touchesMatchingPhase:NSTouchPhaseBegan inView:view]) {
        if (touch.type != NSTouchTypeDirect) continue;
        id<NSObject, NSCopying> identity = touch.identity;
        if (identity == nil) continue;
        GGDirectContact *existing = map[identity];
        if (existing != nil) {
            [self sendTouch:touch contact:existing kind:GG_EV_MOUSE_DRAGGED];
            handledAny = YES;
            continue;
        }
        GGDirectContact *contact = [GGDirectContact new];
        contact.touchId = gg_next_direct_touch_id();
        map[identity] = contact;
        g_active_direct_touch_count += 1;
        [self sendTouch:touch contact:contact kind:GG_EV_MOUSE_DOWN];
        handledAny = YES;
    }
    if (handledAny) {
        if (wasEmpty && self.state == NSGestureRecognizerStatePossible) {
            self.state = NSGestureRecognizerStateBegan;
        } else if (self.state == NSGestureRecognizerStateBegan ||
                   self.state == NSGestureRecognizerStateChanged) {
            self.state = NSGestureRecognizerStateChanged;
        }
    }
}

- (void)touchesMovedWithEvent:(NSEvent *)event {
    if (_contacts == nil || _contacts.count == 0) return;
    BOOL movedAny = NO;
    for (NSTouch *touch in [event touchesMatchingPhase:NSTouchPhaseMoved inView:self.view]) {
        if (touch.type != NSTouchTypeDirect) continue;
        id<NSObject, NSCopying> identity = touch.identity;
        if (identity == nil) continue;
        GGDirectContact *contact = _contacts[identity];
        if (contact == nil) continue;
        [self sendTouch:touch contact:contact kind:GG_EV_MOUSE_DRAGGED];
        movedAny = YES;
    }
    if (movedAny && (self.state == NSGestureRecognizerStateBegan ||
                     self.state == NSGestureRecognizerStateChanged)) {
        self.state = NSGestureRecognizerStateChanged;
    }
}

- (void)touchesEndedWithEvent:(NSEvent *)event {
    if (_contacts == nil || _contacts.count == 0) return;
    BOOL endedAny = NO;
    for (NSTouch *touch in [event touchesMatchingPhase:NSTouchPhaseEnded inView:self.view]) {
        if (touch.type != NSTouchTypeDirect) continue;
        id<NSObject, NSCopying> identity = touch.identity;
        if (identity == nil) continue;
        if ([self removeAndFinishIdentity:identity touch:touch]) {
            endedAny = YES;
        }
    }
    if (endedAny) {
        if (_contacts.count == 0) {
            if (self.state == NSGestureRecognizerStateBegan ||
                self.state == NSGestureRecognizerStateChanged) {
                self.state = NSGestureRecognizerStateEnded;
            }
            gg_flush_deferred_context_notify_soon();
        } else if (self.state == NSGestureRecognizerStateBegan ||
                   self.state == NSGestureRecognizerStateChanged) {
            self.state = NSGestureRecognizerStateChanged;
        }
    }
}

- (void)finishCancellation {
    if (self.state == NSGestureRecognizerStateBegan || self.state == NSGestureRecognizerStateChanged) {
        self.state = _contacts.count ? NSGestureRecognizerStateChanged : NSGestureRecognizerStateCancelled;
    }
    if (!_contacts.count) gg_flush_deferred_context_notify_soon();
}

// The drag can time out without AppKit ever sending touchesEnded/Cancelled.
// Keep concurrent fingers on other controls and the global contact count intact.
- (void)cancelContactWithId:(int32_t)touchId {
    for (id<NSObject, NSCopying> identity in _contacts.allKeys) {
        if (_contacts[identity].touchId == touchId) {
            [self removeAndFinishIdentity:identity touch:nil];
            [self finishCancellation];
            return;
        }
    }
}

- (void)touchesCancelledWithEvent:(NSEvent *)event {
    if (_contacts == nil || _contacts.count == 0) return;
    BOOL cancelledAny = NO;
    for (NSTouch *touch in [event touchesMatchingPhase:NSTouchPhaseCancelled inView:self.view]) {
        if (touch.type != NSTouchTypeDirect) continue;
        id<NSObject, NSCopying> identity = touch.identity;
        if (identity != nil && [self removeAndFinishIdentity:identity touch:nil]) {
            cancelledAny = YES;
        }
    }
    if (_contacts.count > 0) {
        NSMutableSet *stillTouching = [NSMutableSet set];
        for (NSTouch *touch in [event touchesMatchingPhase:NSTouchPhaseTouching inView:self.view]) {
            if (touch.type == NSTouchTypeDirect && touch.identity != nil) {
                [stillTouching addObject:touch.identity];
            }
        }
        NSArray<id<NSObject, NSCopying>> *keys = [_contacts allKeys];
        for (id<NSObject, NSCopying> key in keys) {
            if (![stillTouching containsObject:key]) {
                if ([self removeAndFinishIdentity:key touch:nil]) {
                    cancelledAny = YES;
                }
            }
        }
    }
    if (cancelledAny) [self finishCancellation];
}

- (void)cancelContact {
    if ([self cancelAllContactsEmitEvents:YES]) {
        if (self.state == NSGestureRecognizerStateBegan ||
            self.state == NSGestureRecognizerStateChanged) {
            self.state = NSGestureRecognizerStateCancelled;
        }
    }
}

- (void)reset {
    [self cancelAllContactsEmitEvents:YES];
    [super reset];
}

- (void)dealloc {
    [self cancelAllContactsEmitEvents:NO];
}
@end

static void gg_cancel_view_direct_touches(NSView *view) {
    if (view == nil) return;
    for (NSGestureRecognizer *gr in view.gestureRecognizers) {
        if ([gr isKindOfClass:[GGDirectTouch class]]) {
            [(GGDirectTouch *)gr cancelContact];
        }
    }
}

static void gg_cancel_panel_direct_touches(NSWindow *panel) {
    if (panel == nil) return;
    gg_cancel_view_direct_touches(panel.contentView);
}

void gg_macos_cancel_direct_touch(void *handle, int32_t touch_id) {
    GGPanel *panel = (__bridge GGPanel *)handle;
    for (NSGestureRecognizer *gr in panel.contentView.gestureRecognizers) {
        if ([gr isKindOfClass:[GGDirectTouch class]]) {
            [(GGDirectTouch *)gr cancelContactWithId:touch_id];
        }
    }
}

@implementation GGView {
    NSTrackingArea *_trackingArea;
    BOOL _mouseGrabActive;
}

- (BOOL)acceptsFirstMouse:(NSEvent *)event {
    (void)event;
    return YES;
}

- (BOOL)mouseDownCanMoveWindow {
    return NO;
}

- (void)viewDidHide {
    [super viewDidHide];
    _mouseGrabActive = NO;
    gg_cancel_view_direct_touches(self);
}

- (void)viewWillMoveToWindow:(NSWindow *)newWindow {
    [super viewWillMoveToWindow:newWindow];
    if (newWindow == nil) {
        _mouseGrabActive = NO;
        gg_cancel_view_direct_touches(self);
    }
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
    if (gg_nsevent_is_synthetic(event)) {
        return;
    }
    if (self.role != 12 && gg_should_suppress_synthetic_mouse_for_direct_touch()) {
        _mouseGrabActive = NO;
        return;
    }
    _mouseGrabActive = YES;
    g_suppress_next_view_mouse_up_win_id = 0;
    GgMacRawEvent ev = {0};
    ev.kind = GG_EV_MOUSE_DOWN;
    ev.role = self.role;
    ev.win_id = self.winId;
    ev.flags = gg_event_is_touch_or_tablet(event);
    gg_fill_mouse_coords(self, event, &ev);
    if (self.role == 12) {
        gg_homebar_direct_mouse_down(self.window, ev.global_x, ev.global_y, ev.flags,
                                     (CGEventFlags)event.modifierFlags);
        return;
    }
    gg_rust_push_macos_event(ev);
}

- (void)mouseDragged:(NSEvent *)event {
    if (gg_nsevent_is_synthetic(event)) {
        return;
    }
    if (self.role != 12 &&
        (!_mouseGrabActive || gg_should_suppress_synthetic_mouse_for_direct_touch())) {
        return;
    }
    GgMacRawEvent ev = {0};
    ev.kind = GG_EV_MOUSE_DRAGGED;
    ev.role = self.role;
    ev.win_id = self.winId;
    ev.delta_x = event.deltaX;
    ev.delta_y = event.deltaY;
    ev.flags = gg_event_is_touch_or_tablet(event);
    gg_fill_mouse_coords(self, event, &ev);
    if (self.role == 12) {
        gg_homebar_direct_mouse_dragged(ev.global_x, ev.global_y);
        return;
    }
    gg_rust_push_macos_event(ev);
}

- (void)mouseUp:(NSEvent *)event {
    if (gg_nsevent_is_synthetic(event)) {
        return;
    }
    BOOL hadMouseGrab = _mouseGrabActive;
    _mouseGrabActive = NO;
    if (g_suppress_next_view_mouse_up_win_id != 0 &&
        g_suppress_next_view_mouse_up_win_id == self.winId) {
        g_suppress_next_view_mouse_up_win_id = 0;
        return;
    }
    if (self.role != 12 &&
        (!hadMouseGrab || gg_should_suppress_synthetic_mouse_for_direct_touch())) {
        return;
    }
    GgMacRawEvent ev = {0};
    ev.kind = GG_EV_MOUSE_UP;
    ev.role = self.role;
    ev.win_id = self.winId;
    ev.flags = gg_event_is_touch_or_tablet(event);
    gg_fill_mouse_coords(self, event, &ev);
    if (self.role == 12) {
        gg_homebar_direct_mouse_up(self.window, ev.global_x, ev.global_y);
        gg_flush_deferred_context_notify_soon();
        return;
    }
    gg_rust_push_macos_event(ev);
    gg_flush_deferred_context_notify_soon();
}

- (void)mouseMoved:(NSEvent *)event {
    if (gg_nsevent_is_synthetic(event)) {
        return;
    }
    GgMacRawEvent ev = {0};
    ev.kind = GG_EV_MOUSE_MOVED;
    ev.role = self.role;
    ev.win_id = self.winId;
    gg_fill_mouse_coords(self, event, &ev);
    gg_rust_push_macos_event(ev);
}

- (void)rightMouseDown:(NSEvent *)event {
    if ((self.role != 12 && gg_should_suppress_synthetic_mouse_for_direct_touch()) ||
        gg_nsevent_is_synthetic(event)) {
        return;
    }
    GgMacRawEvent ev = {0};
    ev.kind = GG_EV_RIGHT_MOUSE_DOWN;
    ev.role = self.role;
    ev.win_id = self.winId;
    gg_fill_mouse_coords(self, event, &ev);
    gg_rust_push_macos_event(ev);
}

- (void)scrollWheel:(NSEvent *)event {
    if ((self.role != 12 && gg_should_suppress_synthetic_mouse_for_direct_touch()) ||
        gg_nsevent_is_synthetic(event)) {
        return;
    }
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
static id g_global_key_monitor = nil;
static uint64_t g_escape_seq = 0;
static id g_screen_observer = nil;
static id g_workspace_activate_observer = nil;
static id g_workspace_space_observer = nil;
static dispatch_source_t g_sigint_source = nil;
static dispatch_source_t g_sigterm_source = nil;
static CGEventSourceRef g_event_source = NULL;
static NSStatusItem *g_status_item = nil;
static NSMenuItem *g_update_menu_item = nil;
static NSMenuItem *g_hide_ball_menu_item = nil;
static NSMenuItem *g_autostart_menu_item = nil;

// 智能上下文感知与触屏多选全局状态（均在主线程 RunLoop 访问）
static NSHashTable<NSWindow *> *g_live_panels = nil;
static AXUIElementRef g_ax_system_wide = NULL;
static AXObserverRef g_ax_observer = NULL;
static pid_t g_ax_observed_pid = 0;
static uint64_t g_context_notify_token = 0;

static double g_last_ext_click_x = 0.0;
static double g_last_ext_click_y = 0.0;
static uint8_t g_last_ext_click_is_touch = 0;
static pid_t g_last_click_target_pid = 0;
static bool g_last_click_valid = false;
static uint64_t g_ext_click_seq = 0;

static bool g_finder_multiselect_enabled = false;
static CFMachPortRef g_multiselect_tap = NULL;
static CFRunLoopSourceRef g_multiselect_tap_source = NULL;
static NSMutableDictionary<NSString *, NSValue *> *g_saved_window_frames = nil;

// 语音快捷键物理录制与网页触屏划词/双水滴手柄拖拽全局状态
static bool g_key_capture_active = false;
static uint16_t g_pending_capture_mod_kc = 0xFFFF;
static CFMachPortRef g_key_capture_tap = NULL;
static CFRunLoopSourceRef g_key_capture_tap_source = NULL;

static bool g_touch_select_armed = false;
static bool g_touch_select_stroking = false;
static bool g_touch_select_has_active_range = false;
static bool g_sel_handle_dragging = false;
static bool g_sel_anchors_valid = false;
static pid_t g_sel_anchors_pid = 0;
static CGPoint g_sel_anchor_start = {0.0, 0.0};
static CGPoint g_sel_anchor_end = {0.0, 0.0};
static double g_touch_select_max_dist = 0.0;
static CFMachPortRef g_touch_select_tap = NULL;
static CFRunLoopSourceRef g_touch_select_tap_source = NULL;

void gg_macos_set_finder_multiselect(bool enabled);
void gg_macos_set_touch_select_armed(bool armed);
static void gg_refresh_cached_edge_screens(void);
static void gg_apply_edge_taps_state(void);
static bool gg_has_active_pointer_interaction(void);
static bool g_front_window_is_fullscreen = false;

// AX IPC 超时隔离与高频流式通知节流：
// 默认 AXUIElement 超时为 6.0s，当 Electron / 浏览器渲染进程高负载输出或输入法划词助手并发查询时，
// 无超时的同步 AX IPC 会直接阻塞主线程 CFRunLoop 并触发 CGEventTap 超时失活或感应圆环闪烁。
static const float GG_AX_QUERY_TIMEOUT_SEC = 0.06f;
static const float GG_AX_ACTION_TIMEOUT_SEC = 0.25f;
static const CFAbsoluteTime GG_AX_OBSERVER_MIN_INTERVAL_SEC = 0.16;
static CFAbsoluteTime g_last_context_pushed_at = 0.0;
static bool g_ax_observer_timer_pending = false;
static bool g_context_notify_deferred_by_interaction = false;
static bool g_deferred_interaction_flush_armed = false;

static AXUIElementRef gg_create_ax_app_with_timeout(pid_t pid, float timeoutSec) {
    AXUIElementRef axApp = AXUIElementCreateApplication(pid);
    if (axApp != NULL) {
        AXUIElementSetMessagingTimeout(axApp, timeoutSec);
    }
    return axApp;
}

static void gg_schedule_context_notify(uint64_t delay_ms);

static void gg_arm_deferred_interaction_flush(void) {
    if (g_deferred_interaction_flush_armed) {
        return;
    }
    g_deferred_interaction_flush_armed = true;
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(85 * NSEC_PER_MSEC)),
                   dispatch_get_main_queue(), ^{
                       g_deferred_interaction_flush_armed = false;
                       if (!g_context_notify_deferred_by_interaction) {
                           return;
                       }
                       if (gg_has_active_pointer_interaction()) {
                           gg_arm_deferred_interaction_flush();
                       } else {
                           g_context_notify_deferred_by_interaction = false;
                           gg_schedule_context_notify(35);
                       }
                   });
}

static void gg_flush_deferred_context_notify_soon(void) {
    if (!g_context_notify_deferred_by_interaction) {
        return;
    }
    dispatch_async(dispatch_get_main_queue(), ^{
        if (g_context_notify_deferred_by_interaction && !gg_has_active_pointer_interaction()) {
            g_context_notify_deferred_by_interaction = false;
            gg_schedule_context_notify(38);
        }
    });
}

static void gg_push_context_changed_now(void) {
    if (gg_has_active_pointer_interaction()) {
        g_context_notify_deferred_by_interaction = true;
        gg_arm_deferred_interaction_flush();
        return;
    }
    g_context_notify_deferred_by_interaction = false;
    g_last_context_pushed_at = CFAbsoluteTimeGetCurrent();
    GgMacRawEvent ev = {0};
    ev.kind = GG_EV_CONTEXT_CHANGED;
    gg_rust_push_macos_event(ev);
    gg_post_wakeup_event();
}

// 尾随防抖通知：每次新输入刷新最新 token，确保抬手或选区落定后再精准采集
static void gg_schedule_context_notify(uint64_t delay_ms) {
    uint64_t tok = ++g_context_notify_token;
    dispatch_time_t when = dispatch_time(DISPATCH_TIME_NOW, (int64_t)(delay_ms * NSEC_PER_MSEC));
    dispatch_after(when, dispatch_get_main_queue(), ^{
        if (tok == g_context_notify_token) {
            gg_push_context_changed_now();
        }
    });
}

// 双阶段稳态兜底：用于外部点击抬起/按键抬起后 Finder 异步完成视图选区更新
static void gg_schedule_context_notify_with_settle(uint64_t fast_ms, uint64_t settle_ms) {
    uint64_t tok = ++g_context_notify_token;
    dispatch_time_t when1 = dispatch_time(DISPATCH_TIME_NOW, (int64_t)(fast_ms * NSEC_PER_MSEC));
    dispatch_after(when1, dispatch_get_main_queue(), ^{
        if (tok == g_context_notify_token) {
            gg_push_context_changed_now();
        }
    });
    dispatch_time_t when2 = dispatch_time(DISPATCH_TIME_NOW, (int64_t)(settle_ms * NSEC_PER_MSEC));
    dispatch_after(when2, dispatch_get_main_queue(), ^{
        if (tok == g_context_notify_token) {
            gg_push_context_changed_now();
        }
    });
}

static void gg_ax_observer_callback(AXObserverRef observer, AXUIElementRef element,
                                    CFStringRef notification, void *refcon) {
    (void)observer;
    (void)element;
    (void)notification;
    (void)refcon;
    if (gg_has_active_pointer_interaction()) {
        g_context_notify_deferred_by_interaction = true;
        gg_arm_deferred_interaction_flush();
        return;
    }
    if (g_ax_observer_timer_pending) {
        return;
    }
    CFAbsoluteTime now = CFAbsoluteTimeGetCurrent();
    CFAbsoluteTime elapsed = now - g_last_context_pushed_at;
    uint64_t delay_ms = 40;
    if (elapsed < GG_AX_OBSERVER_MIN_INTERVAL_SEC) {
        uint64_t rem_ms =
            (uint64_t)llround((GG_AX_OBSERVER_MIN_INTERVAL_SEC - elapsed) * 1000.0);
        if (rem_ms > delay_ms) {
            delay_ms = rem_ms;
        }
    }
    g_ax_observer_timer_pending = true;
    uint64_t base_tok = g_context_notify_token;
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(delay_ms * NSEC_PER_MSEC)),
                   dispatch_get_main_queue(), ^{
                       g_ax_observer_timer_pending = false;
                       if (base_tok == g_context_notify_token) {
                           gg_push_context_changed_now();
                       }
                   });
}

static void gg_detach_ax_observer(void) {
    if (g_ax_observer != NULL) {
        CFRunLoopSourceRef src = AXObserverGetRunLoopSource(g_ax_observer);
        if (src != NULL) {
            CFRunLoopRemoveSource(CFRunLoopGetMain(), src, kCFRunLoopDefaultMode);
        }
        CFRelease(g_ax_observer);
        g_ax_observer = NULL;
    }
    g_ax_observed_pid = 0;
}

static void gg_rebind_ax_observer_for_frontmost(void) {
    @autoreleasepool {
        if (!AXIsProcessTrusted()) {
            gg_detach_ax_observer();
            return;
        }
        NSRunningApplication *app = [[NSWorkspace sharedWorkspace] frontmostApplication];
        if (app == nil) {
            gg_detach_ax_observer();
            return;
        }
        pid_t pid = app.processIdentifier;
        pid_t selfPid = [[NSProcessInfo processInfo] processIdentifier];
        if (pid <= 0 || pid == selfPid) {
            return;
        }

        NSString *bid = app.bundleIdentifier.lowercaseString ?: @"";
        if (![bid isEqualToString:@"com.apple.finder"] && g_finder_multiselect_enabled) {
            gg_macos_set_finder_multiselect(false);
        }

        if (pid == g_ax_observed_pid && g_ax_observer != NULL) {
            return;
        }
        gg_detach_ax_observer();

        AXObserverRef obs = NULL;
        if (AXObserverCreate(pid, gg_ax_observer_callback, &obs) != kAXErrorSuccess || obs == NULL) {
            return;
        }
        AXUIElementRef axApp = gg_create_ax_app_with_timeout(pid, GG_AX_QUERY_TIMEOUT_SEC);
        if (axApp == NULL) {
            CFRelease(obs);
            return;
        }

        // 唤醒 Chromium / Electron 应用的惰性无障碍树（仅使用安全的 AXManualAccessibility）
        AXUIElementSetAttributeValue(axApp, CFSTR("AXManualAccessibility"), kCFBooleanTrue);

        CFStringRef notes[] = {
            kAXFocusedWindowChangedNotification,
            kAXFocusedUIElementChangedNotification,
            kAXSelectedChildrenChangedNotification,
            kAXSelectedRowsChangedNotification,
            kAXSelectedTextChangedNotification,
        };
        for (size_t i = 0; i < sizeof(notes) / sizeof(notes[0]); i++) {
            AXObserverAddNotification(obs, axApp, notes[i], NULL);
        }
        CFRelease(axApp);

        CFRunLoopSourceRef src = AXObserverGetRunLoopSource(obs);
        if (src != NULL) {
            CFRunLoopAddSource(CFRunLoopGetMain(), src, kCFRunLoopDefaultMode);
        }
        g_ax_observer = obs;
        g_ax_observed_pid = pid;
    }
}

static bool gg_point_in_live_panels(CGPoint ptTopLeft) {
    if (g_live_panels == nil) return false;
    double h0 = gg_primary_screen_height();
    NSPoint cocoaPt = NSMakePoint(ptTopLeft.x, h0 - ptTopLeft.y);
    for (NSWindow *win in g_live_panels) {
        if (win != nil && win.isVisible && !win.ignoresMouseEvents) {
            if (NSPointInRect(cocoaPt, win.frame)) {
                return true;
            }
        }
    }
    return false;
}

static bool gg_frontmost_is_finder(void) {
    NSRunningApplication *app = [[NSWorkspace sharedWorkspace] frontmostApplication];
    if (app == nil || app.bundleIdentifier == nil) return false;
    return [app.bundleIdentifier.lowercaseString isEqualToString:@"com.apple.finder"];
}

static bool gg_point_in_frontmost_finder_titlebar(CGPoint pt) {
    NSRunningApplication *app = [[NSWorkspace sharedWorkspace] frontmostApplication];
    if (app == nil) return false;
    pid_t pid = app.processIdentifier;
    if (pid <= 0 || !AXIsProcessTrusted()) return false;

    AXUIElementRef axApp = gg_create_ax_app_with_timeout(pid, GG_AX_QUERY_TIMEOUT_SEC);
    if (axApp == NULL) return false;
    CFTypeRef axWin = NULL;
    AXError err = AXUIElementCopyAttributeValue(axApp, kAXFocusedWindowAttribute, &axWin);
    CFRelease(axApp);
    if (err != kAXErrorSuccess || axWin == NULL) {
        return false;
    }
    CFTypeRef posVal = NULL;
    CFTypeRef sizeVal = NULL;
    CGPoint wpos = CGPointZero;
    CGSize wsize = CGSizeZero;
    bool inTopBar = false;
    if (AXUIElementCopyAttributeValue((AXUIElementRef)axWin, kAXPositionAttribute, &posVal) ==
            kAXErrorSuccess &&
        posVal != NULL) {
        AXValueGetValue((AXValueRef)posVal, kAXValueCGPointType, &wpos);
        CFRelease(posVal);
        if (AXUIElementCopyAttributeValue((AXUIElementRef)axWin, kAXSizeAttribute, &sizeVal) ==
                kAXErrorSuccess &&
            sizeVal != NULL) {
            AXValueGetValue((AXValueRef)sizeVal, kAXValueCGSizeType, &wsize);
            CFRelease(sizeVal);
            if (pt.x >= wpos.x && pt.x <= wpos.x + wsize.width && pt.y >= wpos.y &&
                pt.y <= wpos.y + 54.0) {
                inTopBar = true;
            }
        }
    }
    CFRelease(axWin);
    return inTopBar;
}

static CGEventRef gg_multiselect_tap_cb(CGEventTapProxy proxy, CGEventType type, CGEventRef event,
                                        void *refcon) {
    (void)proxy;
    (void)refcon;
    if (type == kCGEventTapDisabledByTimeout || type == kCGEventTapDisabledByUserInput) {
        if (g_finder_multiselect_enabled && g_multiselect_tap != NULL) {
            CGEventTapEnable(g_multiselect_tap, true);
        }
        return event;
    }
    if (!g_finder_multiselect_enabled || event == NULL) {
        return event;
    }
    if (!gg_frontmost_is_finder()) {
        g_finder_multiselect_enabled = false;
        if (g_multiselect_tap != NULL) {
            CGEventTapEnable(g_multiselect_tap, false);
        }
        gg_schedule_context_notify(10);
        return event;
    }
    CGPoint pt = CGEventGetLocation(event);
    if (gg_point_in_live_panels(pt) || gg_point_in_frontmost_finder_titlebar(pt)) {
        return event;
    }
    CGEventFlags flags = CGEventGetFlags(event);
    CGEventSetFlags(event, flags | kCGEventFlagMaskCommand);
    return event;
}

@interface GGTrayTarget : NSObject <NSMenuDelegate>
- (void)onTogglePanel:(id)sender;
- (void)onOpenMissionControl:(id)sender;
- (void)onToggleHideBall:(id)sender;
- (void)onToggleAutostart:(id)sender;
- (void)onOpenSettings:(id)sender;
- (void)onOpenEdgeSettings:(id)sender;
- (void)onOpenContextConfig:(id)sender;
- (void)onOpenAgentConfig:(id)sender;
- (void)onCheckUpdate:(id)sender;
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
- (void)onOpenMissionControl:(id)sender {
    (void)sender;
    GgMacRawEvent ev = {0};
    ev.kind = GG_EV_TRAY_MISSION_CONTROL;
    gg_rust_push_macos_event(ev);
    gg_post_wakeup_event();
}
- (void)onToggleHideBall:(id)sender {
    (void)sender;
    GgMacRawEvent ev = {0};
    ev.kind = GG_EV_TRAY_TOGGLE_HIDE_BALL;
    gg_rust_push_macos_event(ev);
    gg_post_wakeup_event();
}
- (void)onToggleAutostart:(id)sender {
    (void)sender;
    GgMacRawEvent ev = {0};
    ev.kind = GG_EV_TRAY_TOGGLE_AUTOSTART;
    gg_rust_push_macos_event(ev);
    gg_post_wakeup_event();
}
- (void)menuNeedsUpdate:(NSMenu *)menu {
    (void)menu;
    if (g_autostart_menu_item != nil) {
        g_autostart_menu_item.state =
            gg_rust_is_autostart_enabled() ? NSControlStateValueOn : NSControlStateValueOff;
    }
}
- (void)onOpenSettings:(id)sender {
    (void)sender;
    GgMacRawEvent ev = {0};
    ev.kind = GG_EV_TRAY_OPEN_SETTINGS;
    gg_rust_push_macos_event(ev);
    gg_post_wakeup_event();
}
- (void)onOpenEdgeSettings:(id)sender {
    (void)sender;
    GgMacRawEvent ev = {0};
    ev.kind = GG_EV_TRAY_OPEN_EDGE_SETTINGS;
    gg_rust_push_macos_event(ev);
    gg_post_wakeup_event();
}
- (void)onOpenContextConfig:(id)sender {
    (void)sender;
    GgMacRawEvent ev = {0};
    ev.kind = GG_EV_TRAY_OPEN_CONTEXT_CONFIG;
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
- (void)onCheckUpdate:(id)sender {
    (void)sender;
    GgMacRawEvent ev = {0};
    ev.kind = GG_EV_TRAY_CHECK_UPDATE;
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
    menu.delegate = g_tray_target;

    NSMenuItem *toggleItem = [[NSMenuItem alloc] initWithTitle:@"展开 / 收起工作台"
                                                        action:@selector(onTogglePanel:)
                                                 keyEquivalent:@""];
    toggleItem.target = g_tray_target;
    [menu addItem:toggleItem];

    g_hide_ball_menu_item = [[NSMenuItem alloc] initWithTitle:@"隐藏悬浮球"
                                                       action:@selector(onToggleHideBall:)
                                                keyEquivalent:@""];
    g_hide_ball_menu_item.target = g_tray_target;
    [menu addItem:g_hide_ball_menu_item];

    [menu addItem:[NSMenuItem separatorItem]];

    g_autostart_menu_item = [[NSMenuItem alloc] initWithTitle:@"开机自动启动"
                                                       action:@selector(onToggleAutostart:)
                                                keyEquivalent:@""];
    g_autostart_menu_item.target = g_tray_target;
    g_autostart_menu_item.state =
        gg_rust_is_autostart_enabled() ? NSControlStateValueOn : NSControlStateValueOff;
    [menu addItem:g_autostart_menu_item];

    NSMenuItem *settingsItem = [[NSMenuItem alloc] initWithTitle:@"偏好设置…"
                                                          action:@selector(onOpenSettings:)
                                                   keyEquivalent:@","];
    settingsItem.target = g_tray_target;
    [menu addItem:settingsItem];

    g_update_menu_item = [[NSMenuItem alloc] initWithTitle:@"检查更新…"
                                                    action:@selector(onCheckUpdate:)
                                             keyEquivalent:@""];
    g_update_menu_item.target = g_tray_target;
    [menu addItem:g_update_menu_item];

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
        // 先将系统 HID 源的本地事件抑制窗口设为 0，避免 CGWarpMouseCursorPosition 触发默认 250ms 硬件输入冻结
        CGEventSourceRef hidSrc = CGEventSourceCreate(kCGEventSourceStateHIDSystemState);
        if (hidSrc != NULL) {
            CGEventSourceSetLocalEventsSuppressionInterval(hidSrc, 0.0);
            CFRelease(hidSrc);
        }
        // 使用独立私有事件源合成键鼠与滚轮事件，避免按住浮层面板时将物理左键按下态混入合成事件
        g_event_source = CGEventSourceCreate(kCGEventSourceStatePrivate);
        if (g_event_source != NULL) {
            CGEventSourceSetLocalEventsSuppressionInterval(g_event_source, 0.0);
            // The drag filter is independent of the post-event suppression interval.
            CGEventSourceSetLocalEventsFilterDuringSuppressionState(
                g_event_source, kCGEventFilterMaskPermitAllEvents, kCGEventSuppressionStateRemoteMouseDrag);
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

static bool g_trackpad_capture_active = false;
static bool g_trackpad_detected_abs_hid = false;
static uint32_t g_trackpad_capture_role = 0;
static uint64_t g_trackpad_capture_win_id = 0;
static CGPoint g_trackpad_last_abs_pt = {0.0, 0.0};
static CGPoint g_trackpad_expected_cursor_pt = {0.0, 0.0};
static CFMachPortRef g_trackpad_drag_tap = NULL;
static CFRunLoopSourceRef g_trackpad_drag_tap_source = NULL;
static bool g_bar_direct_down = false;

static bool gg_has_active_pointer_interaction(void) {
    return gg_has_active_direct_touch() || g_trackpad_capture_active || g_bar_direct_down ||
           g_sel_handle_dragging || g_touch_select_stroking || ([NSEvent pressedMouseButtons] != 0);
}

static NSWindowCollectionBehavior gg_overlay_collection_behavior(void) {
    NSWindowCollectionBehavior behavior = NSWindowCollectionBehaviorCanJoinAllSpaces |
                                          NSWindowCollectionBehaviorFullScreenAuxiliary |
                                          NSWindowCollectionBehaviorFullScreenDisallowsTiling |
                                          NSWindowCollectionBehaviorStationary |
                                          NSWindowCollectionBehaviorIgnoresCycle;
    if (@available(macOS 13.0, *)) {
        // 允许非激活浮层加入任意前台应用的台前调度（Stage Manager）舞台集合与原生全屏空间，
        // 避免 NSPanel 默认按 Auxiliary 归属后台 Accessory 应用而在开启台前调度时被隐藏。
        behavior |= NSWindowCollectionBehaviorCanJoinAllApplications;
    }
    return behavior;
}

static void gg_reassert_live_panels_visibility(void) {
    if (g_live_panels == nil || gg_has_active_pointer_interaction()) {
        return;
    }
    NSMutableArray<GGPanel *> *panels = [NSMutableArray array];
    for (NSWindow *win in g_live_panels) {
        if (win != nil && [win isKindOfClass:[GGPanel class]]) {
            GGPanel *panel = (GGPanel *)win;
            if (panel.ggDesiredVisible) {
                [panels addObject:panel];
            }
        }
    }
    if (panels.count == 0) return;

    [panels sortUsingComparator:^NSComparisonResult(GGPanel *a, GGPanel *b) {
        if (a.ggDesiredLevel != b.ggDesiredLevel) {
            return a.ggDesiredLevel < b.ggDesiredLevel ? NSOrderedAscending : NSOrderedDescending;
        }
        if (a.ggWinId != b.ggWinId) {
            return a.ggWinId < b.ggWinId ? NSOrderedAscending : NSOrderedDescending;
        }
        return NSOrderedSame;
    }];

    // 重要：绝不对已可见的 CanJoinAllSpaces | CanJoinAllApplications 浮层做无条件 orderFrontRegardless
    // 或 orderOut + MoveToActiveSpace 强制拉拽——在多显示器独立空间或台前调度下，跨屏触控与光标注入会触发
    // ActiveSpace 切换，强制重排所有面板会引发持续合成刷新、光标所有权闪烁及按住拖拽手势中断。
    NSWindowCollectionBehavior targetBehavior = gg_overlay_collection_behavior();
    for (GGPanel *panel in panels) {
        bool needOrderFront = ![panel isVisible];
        if ([panel collectionBehavior] != targetBehavior) {
            [panel setCollectionBehavior:targetBehavior];
        }
        if ([panel level] != panel.ggDesiredLevel) {
            [panel setLevel:panel.ggDesiredLevel];
        }
        if (needOrderFront) {
            [panel orderFrontRegardless];
        }
    }
}

// Erhai's input method uses non-activating panels. Showing a panel from its
// status item need not change the focused app, AX selection or screen size.
static void gg_update_keyboard_bounds(pid_t pid) {
    static CGRect last = {0};
    CGRect bounds = CGRectNull;
    if (pid > 0) {
        CGRect primary = CGDisplayBounds(CGMainDisplayID());
        NSArray *windows = CFBridgingRelease(CGWindowListCopyWindowInfo(
            kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements, kCGNullWindowID));
        if (!windows) return;
        for (NSDictionary *entry in windows) {
            if ([entry[(__bridge NSString *)kCGWindowOwnerPID] intValue] != pid ||
                [entry[(__bridge NSString *)kCGWindowLayer] integerValue] <= NSPopUpMenuWindowLevel ||
                [entry[(__bridge NSString *)kCGWindowAlpha] doubleValue] <= 0) continue;
            CGRect rect;
            NSDictionary *raw = entry[(__bridge NSString *)kCGWindowBounds];
            if (!raw || !CGRectMakeWithDictionaryRepresentation((__bridge CFDictionaryRef)raw, &rect))
                continue;
            rect = CGRectIntersection(rect, primary);
            // Exclude the menu bar item and tooltip. Split keyboards have two panels.
            if (rect.size.height < 100 || rect.size.width < 160) continue;
            bounds = CGRectUnion(bounds, rect);
        }
    }
    bounds = CGRectIsNull(bounds) ? CGRectZero : CGRectIntegral(bounds);
    if (CGRectEqualToRect(bounds, last)) return;
    last = bounds;
    GgMacRawEvent ev = {.kind = GG_EV_KEYBOARD_BOUNDS,
                        .global_x = bounds.origin.x, .global_y = bounds.origin.y,
                        .width = (uint32_t)bounds.size.width, .height = (uint32_t)bounds.size.height};
    gg_rust_push_macos_event(ev);
    gg_post_wakeup_event();
}

static NSString *const GGKeyboardBundle = @"org.erhai.inputmethod.touchkeyboard";

static void gg_watch_keyboard(NSRunningApplication *app) {
    static NSTimer *timer = nil;
    [timer invalidate];
    timer = nil;
    if (!app || app.terminated) {
        gg_update_keyboard_bounds(0);
        return;
    }
    gg_update_keyboard_bounds(app.processIdentifier);
    timer = [NSTimer scheduledTimerWithTimeInterval:0.30 repeats:YES block:^(NSTimer *tick) {
        if (app.terminated) {
            [tick invalidate];
            gg_update_keyboard_bounds(0);
        } else if (!gg_has_active_pointer_interaction()) {
            gg_update_keyboard_bounds(app.processIdentifier);
        }
    }];
    timer.tolerance = 0.06;
}

bool gg_macos_standard_function_keys(void) {
    // 未设置时遵循 Apple 键盘默认的系统功能层，兼容旧的独立键盘偏好域。
    Boolean valid = false;
    Boolean standard = CFPreferencesGetAppBooleanValue(
        CFSTR("com.apple.keyboard.fnState"), kCFPreferencesCurrentApplication, &valid);
    return valid ? standard : CFPreferencesGetAppBooleanValue(
        CFSTR("fnState"), CFSTR("com.apple.keyboard"), NULL);
}

static void gg_request_drag_lock_cancel(void) {
    gg_rust_push_macos_event((GgMacRawEvent){.kind = GG_EV_CANCEL_DRAG_LOCK});
    gg_post_wakeup_event();
}

void gg_macos_init(void) {
    @autoreleasepool {
        [NSApplication sharedApplication];
        [NSApp setActivationPolicy:NSApplicationActivationPolicyAccessory];
        [NSApp finishLaunching];
        gg_setup_status_bar_item();
        [NSWorkspace.sharedWorkspace.notificationCenter
            addObserverForName:NSWorkspaceDidLaunchApplicationNotification
                        object:nil queue:NSOperationQueue.mainQueue
                    usingBlock:^(NSNotification *note) {
                        NSRunningApplication *app = note.userInfo[NSWorkspaceApplicationKey];
                        if ([app.bundleIdentifier isEqualToString:GGKeyboardBundle]) gg_watch_keyboard(app);
                    }];
        gg_watch_keyboard([NSRunningApplication runningApplicationsWithBundleIdentifier:GGKeyboardBundle].firstObject);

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

        // 监听外部应用点击与抬起：记录虚拟触控板目标、关闭粘滞轮盘，并触发智能上下文与标题栏命中感知
        g_live_panels = [NSHashTable weakObjectsHashTable];
        g_saved_window_frames = [NSMutableDictionary dictionary];
        g_ax_system_wide = AXUIElementCreateSystemWide();
        if (g_ax_system_wide != NULL) {
            // 设置进程级 AX IPC 默认超时上限（覆盖所有子元素查询），防止目标进程卡顿阻塞主线程 RunLoop
            AXUIElementSetMessagingTimeout(g_ax_system_wide, GG_AX_QUERY_TIMEOUT_SEC);
        }

        NSEventMask extMask = NSEventMaskLeftMouseDown | NSEventMaskLeftMouseUp |
                              NSEventMaskRightMouseDown | NSEventMaskRightMouseUp;
        g_global_mouse_monitor = [NSEvent
            addGlobalMonitorForEventsMatchingMask:extMask
                                          handler:^(NSEvent *event) {
                                              if (g_sel_handle_dragging ||
                                                  gg_nsevent_is_synthetic(event)) {
                                                  return;
                                              }
                                              NSPoint loc = [NSEvent mouseLocation];
                                              double h0 = gg_primary_screen_height();
                                              double gx = loc.x;
                                              double gy = h0 - loc.y;
                                              NSEventType et = event.type;

                                              if ((et == NSEventTypeLeftMouseDown ||
                                                   et == NSEventTypeRightMouseDown) &&
                                                  !g_touch_select_armed &&
                                                  !g_touch_select_stroking) {
                                                  g_touch_select_has_active_range = false;
                                                  g_sel_anchors_valid = true;
                                                  NSRunningApplication *fApp =
                                                      [[NSWorkspace sharedWorkspace] frontmostApplication];
                                                  g_sel_anchors_pid =
                                                      fApp ? fApp.processIdentifier : 0;
                                                  g_sel_anchor_start = CGPointMake(gx, gy);
                                                  g_sel_anchor_end = CGPointMake(gx, gy);
                                              } else if (et == NSEventTypeLeftMouseUp &&
                                                         !g_touch_select_stroking &&
                                                         g_sel_anchors_valid) {
                                                  g_sel_anchor_end = CGPointMake(gx, gy);
                                              }

                                              g_last_ext_click_x = gx;
                                              g_last_ext_click_y = gy;
                                              g_last_ext_click_is_touch =
                                                  gg_event_is_touch_or_tablet(event);
                                              g_last_click_valid = true;
                                              g_ext_click_seq++;
                                              NSRunningApplication *front =
                                                  [[NSWorkspace sharedWorkspace] frontmostApplication];
                                              g_last_click_target_pid =
                                                  front ? front.processIdentifier : 0;

                                              if (et == NSEventTypeLeftMouseDown ||
                                                  et == NSEventTypeRightMouseDown) {
                                                  GgMacRawEvent ev = {0};
                                                  ev.kind = GG_EV_EXTERNAL_MOUSE_DOWN;
                                                  ev.global_x = gx;
                                                  ev.global_y = gy;
                                                  ev.flags = g_last_ext_click_is_touch;
                                                  gg_rust_push_macos_event(ev);
                                                  gg_post_wakeup_event();
                                                  gg_schedule_context_notify(38);
                                              } else {
                                                  gg_schedule_context_notify_with_settle(35, 145);
                                              }
                                          }];

        // 监听外部键盘抬起（如方向键切换选中文件、Esc 退出重命名、Cmd+A 全选、Cmd+Delete 删除后刷新选区）
        g_global_key_monitor = [NSEvent
            addGlobalMonitorForEventsMatchingMask:NSEventMaskKeyUp
                                          handler:^(NSEvent *event) {
                                              if (event.keyCode == 0x35) {
                                                  g_escape_seq++;
                                                  gg_request_drag_lock_cancel();
                                              }
                                              // 键盘操作意味着焦点回到窗口内容，自动退出纯标题栏命中态
                                              g_last_click_valid = false;
                                              gg_schedule_context_notify_with_settle(32, 130);
                                          }];

        void (^cancelDrag)(NSNotification *) = ^(NSNotification *note) {
            (void)note;
            gg_request_drag_lock_cancel();
        };
        for (NSNotificationName name in @[NSWorkspaceScreensDidSleepNotification,
                                          NSWorkspaceWillSleepNotification,
                                          NSWorkspaceSessionDidResignActiveNotification]) {
            [NSWorkspace.sharedWorkspace.notificationCenter
                addObserverForName:name object:nil queue:NSOperationQueue.mainQueue usingBlock:cancelDrag];
        }
        [NSDistributedNotificationCenter.defaultCenter
            addObserverForName:@"com.apple.screenIsLocked" object:nil
                         queue:NSOperationQueue.mainQueue usingBlock:cancelDrag];

        g_workspace_activate_observer = [[[NSWorkspace sharedWorkspace] notificationCenter]
            addObserverForName:NSWorkspaceDidActivateApplicationNotification
                        object:nil
                         queue:[NSOperationQueue mainQueue]
                    usingBlock:^(NSNotification *note) {
                        (void)note;
                        g_touch_select_has_active_range = false;
                        g_sel_anchors_valid = false;
                        if (g_touch_select_armed) {
                            gg_macos_set_touch_select_armed(false);
                        }
                        gg_reassert_live_panels_visibility();
                        gg_rebind_ax_observer_for_frontmost();
                        gg_schedule_context_notify(30);
                    }];

        g_workspace_space_observer = [[[NSWorkspace sharedWorkspace] notificationCenter]
            addObserverForName:NSWorkspaceActiveSpaceDidChangeNotification
                        object:nil
                         queue:[NSOperationQueue mainQueue]
                    usingBlock:^(NSNotification *note) {
                        (void)note;
                        if (gg_has_active_pointer_interaction()) {
                            return;
                        }
                        gg_reassert_live_panels_visibility();
                        gg_rebind_ax_observer_for_frontmost();
                        gg_schedule_context_notify(60);
                    }];

        gg_rebind_ax_observer_for_frontmost();
        gg_refresh_cached_edge_screens();
        gg_schedule_context_notify(60);

        g_screen_observer = [[NSNotificationCenter defaultCenter]
            addObserverForName:NSApplicationDidChangeScreenParametersNotification
                        object:nil
                         queue:[NSOperationQueue mainQueue]
                    usingBlock:^(NSNotification *note) {
                        (void)note;
                        gg_reassert_live_panels_visibility();
                        gg_refresh_cached_edge_screens();
                        uint32_t sw = 1440, sh = 900;
                        int32_t sc = 2;
                        gg_macos_get_screen_info(&sw, &sh, &sc);
                        GgMacRawEvent ev = {0};
                        ev.kind = GG_EV_SCREEN_CHANGED;
                        ev.width = sw;
                        ev.height = sh;
                        ev.scale = sc;
                        gg_rust_push_macos_event(ev);
                        gg_post_wakeup_event();
                    }];

        // 系统切换标准功能键偏好时通知已打开的键盘，无需在每帧查询偏好。
        [[NSDistributedNotificationCenter defaultCenter]
            addObserverForName:@"com.apple.keyboard.fnstatedidchange"
                        object:nil
                         queue:NSOperationQueue.mainQueue
                    usingBlock:^(NSNotification *note) {
                        (void)note;
                        GgMacRawEvent ev = {0};
                        ev.kind = GG_EV_FUNCTION_KEYS_CHANGED;
                        ev.flags = gg_macos_standard_function_keys() ? 1 : 0;
                        gg_rust_push_macos_event(ev);
                        gg_post_wakeup_event();
                    }];

        static id s_appearance_observer = nil;
        s_appearance_observer = [[NSDistributedNotificationCenter defaultCenter]
            addObserverForName:@"AppleInterfaceThemeChangedNotification"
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
                        gg_post_wakeup_event();
                    }];
        (void)s_appearance_observer;
    }
}

// PingFang may be a system-managed font asset rather than a file in /System/Library/Fonts.
size_t gg_macos_pingfang_path(uint8_t *buffer, size_t capacity) {
    @autoreleasepool {
        NSFont *font = [NSFont fontWithName:@"PingFangSC-Regular" size:14];
        NSURL *url = [font.fontDescriptor objectForKey:(__bridge NSString *)kCTFontURLAttribute];
        if (!url.isFileURL || ![url getFileSystemRepresentation:(char *)buffer maxLength:capacity]) {
            return 0;
        }
        return strlen((const char *)buffer);
    }
}

bool gg_macos_is_dark_mode(void) {
    @autoreleasepool {
        if (NSApp != nil) {
            NSAppearance *app = [NSApp effectiveAppearance];
            if (app != nil) {
                NSAppearanceName match = [app bestMatchFromAppearancesWithNames:@[
                    NSAppearanceNameAqua, NSAppearanceNameDarkAqua
                ]];
                if (match != nil) {
                    return [match isEqualToString:NSAppearanceNameDarkAqua];
                }
            }
        }
        NSString *style =
            [[NSUserDefaults standardUserDefaults] stringForKey:@"AppleInterfaceStyle"];
        return (style != nil && [style caseInsensitiveCompare:@"Dark"] == NSOrderedSame);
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

// Native-only, never routes an event to a Rust surface.
static const uint32_t GG_DIRECT_CURSOR_ROLE = 17;

void *gg_macos_window_create_with_input(uint32_t role, uint64_t win_id, int32_t x, int32_t y,
                                        uint32_t w, uint32_t h, bool ignores_mouse) {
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
        [panel setCanHide:NO];
        [panel setAnimationBehavior:NSWindowAnimationBehaviorNone];
        [panel setOpaque:NO];
        [panel setBackgroundColor:[NSColor clearColor]];
        [panel setHasShadow:NO];
        NSInteger winLevel = (role == 12 || role == 15 || role == 16)
                                 ? (NSPopUpMenuWindowLevel + 2)
                                 : ((role == 1 || role == 5 || role == 8 || role == 9)
                                        ? (NSPopUpMenuWindowLevel + 1)
                                        : NSPopUpMenuWindowLevel);
        if (role == GG_DIRECT_CURSOR_ROLE) winLevel = NSPopUpMenuWindowLevel + 3;
        panel.ggDesiredVisible = YES;
        panel.ggDesiredIgnoresMouse = ignores_mouse ? YES : NO;
        panel.ggDesiredLevel = winLevel;
        panel.ggWinId = win_id;
        [panel setLevel:winLevel];
        [panel setCollectionBehavior:gg_overlay_collection_behavior()];
        [panel setFrame:rect display:NO];
        [panel setAcceptsMouseMovedEvents:!ignores_mouse];
        [panel setIgnoresMouseEvents:ignores_mouse ? YES : NO];
        [panel setMovable:NO];

        GGView *view = [[GGView alloc] initWithFrame:NSMakeRect(0, 0, (double)w, (double)h)];
        view.role = role;
        view.winId = win_id;
        // Attach direct-touch recognizer to all interactive GestureGear panels
        // (excluding HomeBar grab pill role 12 and click-through HUDs role 15/16).
        if (!ignores_mouse && role != 12 && role != 15 && role != 16) {
            GGDirectTouch *direct = [[GGDirectTouch alloc] initWithTarget:nil action:nil];
            direct.allowedTouchTypes = NSTouchTypeMaskDirect;
            [view addGestureRecognizer:direct];
        }
        [view setWantsLayer:YES];
        view.layer.opaque = NO;
        view.layer.backgroundColor = CGColorGetConstantColor(kCGColorClear);
        view.layer.contentsGravity = kCAGravityResize;

        [panel setContentView:view];
        [panel orderFrontRegardless];
        if (g_live_panels != nil) {
            [g_live_panels addObject:panel];
        }

        return (__bridge_retained void *)panel;
    }
}

void *gg_macos_window_create(uint32_t role, uint64_t win_id, int32_t x, int32_t y, uint32_t w,
                             uint32_t h) {
    return gg_macos_window_create_with_input(role, win_id, x, y, w, h, false);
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

void gg_macos_window_set_opacity(void *handle, double opacity) {
    if (!handle) return;
    [(__bridge GGPanel *)handle setAlphaValue:opacity];
}

void gg_macos_window_set_ignores_mouse(void *handle, bool ignores) {
    if (!handle) return;
    @autoreleasepool {
        GGPanel *panel = (__bridge GGPanel *)handle;
        panel.ggDesiredIgnoresMouse = ignores ? YES : NO;
        [panel setAcceptsMouseMovedEvents:!ignores];
        [panel setIgnoresMouseEvents:ignores ? YES : NO];
    }
}

void gg_macos_window_clear_contents(void *handle) {
    if (!handle) return;
    @autoreleasepool {
        GGPanel *panel = (__bridge GGPanel *)handle;
        NSView *view = panel.contentView;
        if (!view || !view.layer) return;
        [CATransaction begin];
        [CATransaction setDisableActions:YES];
        view.layer.contents = nil;
        [CATransaction commit];
    }
}

void gg_macos_window_set_visible(void *handle, bool visible) {
    if (!handle) return;
    @autoreleasepool {
        GGPanel *panel = (__bridge GGPanel *)handle;
        panel.ggDesiredVisible = visible ? YES : NO;
        if (visible) {
            [panel setCollectionBehavior:gg_overlay_collection_behavior()];
            [panel setLevel:panel.ggDesiredLevel];
            [panel setAcceptsMouseMovedEvents:!panel.ggDesiredIgnoresMouse];
            [panel setIgnoresMouseEvents:panel.ggDesiredIgnoresMouse];
            [panel orderFrontRegardless];
        } else {
            gg_cancel_panel_direct_touches(panel);
            [panel setIgnoresMouseEvents:YES];
            [panel orderOut:nil];
        }
    }
}

// Only the two contact circles move on a drag. Keep the much more expensive
// trackpad background out of the event tap's critical path.
void gg_macos_trackpad_contact(void *handle, float x, float y, float scale,
                               uint8_t r, uint8_t g, uint8_t b) {
    if (!handle) return;
    @autoreleasepool {
        GGView *view = (GGView *)[(__bridge GGPanel *)handle contentView];
        if (!view.layer || (!view.contact && scale <= 0)) return;
        [CATransaction begin];
        [CATransaction setDisableActions:YES];
        if (scale <= 0) {
            [view.contact removeFromSuperlayer];
            view.contact = nil;
        } else {
            if (!view.contact) {
                CALayer *halo = [CALayer layer];
                CALayer *dot = [CALayer layer];
                NSColor *accent = [NSColor colorWithSRGBRed:r / 255.0 green:g / 255.0
                                                       blue:b / 255.0 alpha:1];
                halo.backgroundColor = [accent colorWithAlphaComponent:52 / 255.0].CGColor;
                dot.backgroundColor = [accent colorWithAlphaComponent:205 / 255.0].CGColor;
                halo.cornerRadius = 14.0 * scale;
                dot.cornerRadius = 4.8 * scale;
                halo.bounds = CGRectMake(0, 0, 2 * halo.cornerRadius, 2 * halo.cornerRadius);
                dot.bounds = CGRectMake(0, 0, 2 * dot.cornerRadius, 2 * dot.cornerRadius);
                dot.position = CGPointMake(halo.cornerRadius, halo.cornerRadius);
                [halo addSublayer:dot];
                [view.layer addSublayer:halo];
                view.contact = halo;
            }
            view.contact.position = [view convertPointToLayer:NSMakePoint(x, view.bounds.size.height - y)];
        }
        [CATransaction commit];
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
        if ([panel hasShadow]) {
            [panel invalidateShadow];
        }
    }
}

void gg_macos_window_destroy(void *handle) {
    if (!handle) return;
    @autoreleasepool {
        GGPanel *panel = (__bridge_transfer GGPanel *)handle;
        gg_cancel_panel_direct_touches(panel);
        panel.ggDesiredVisible = NO;
        if (g_live_panels != nil) {
            [g_live_panels removeObject:panel];
        }
        [panel setIgnoresMouseEvents:YES];
        [panel orderOut:nil];
        [panel close];
    }
}

bool gg_macos_get_external_cursor_pos(double *out_x, double *out_y) {
    @autoreleasepool {
        CGEventRef ev = CGEventCreate(NULL);
        if (!ev) return false;
        CGPoint pt = CGEventGetLocation(ev);
        CFRelease(ev);
        if (gg_point_in_live_panels(pt)) return false;
        if (out_x) *out_x = pt.x;
        if (out_y) *out_y = pt.y;
        return true;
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

// The OS obscures its pointer on each direct NSTouch sample. Keep an opaque
// AppKit arrow above the optional beacon without changing the global hide count.
static CGPoint gg_direct_cursor_origin(NSCursor *cursor, CGPoint target) {
    NSPoint hot = cursor.hotSpot; // measured from the top left of the image
    return CGPointMake(round(target.x - hot.x), round(target.y - hot.y));
}

bool gg_macos_direct_cursor_update(void **handle, double *x, double *y) {
    @autoreleasepool {
        if (!handle || !x || !y || (!*handle && !AXIsProcessTrusted())) return false;
        CGPoint target = gg_clamp_to_displays(*x, *y);
        *x = target.x;
        *y = target.y;
        NSCursor *arrow = NSCursor.arrowCursor;
        NSSize size = arrow.image.size;
        if (size.width <= 0 || size.height <= 0) return false;
        CGPoint origin = gg_direct_cursor_origin(arrow, target);
        if (!*handle) {
            *handle = gg_macos_window_create_with_input(GG_DIRECT_CURSOR_ROLE, 0, origin.x, origin.y,
                                                       ceil(size.width), ceil(size.height), true);
            if (!*handle) return false;
            GGPanel *panel = (__bridge GGPanel *)*handle;
            NSImageView *image = [[NSImageView alloc] initWithFrame:panel.contentView.bounds];
            image.imageScaling = NSImageScaleNone;
            image.imageAlignment = NSImageAlignTopLeft;
            image.image = arrow.image;
            [panel.contentView addSubview:image];
        } else {
            GGPanel *panel = (__bridge GGPanel *)*handle;
            NSPoint pos = NSMakePoint(origin.x, gg_primary_screen_height() - origin.y - panel.frame.size.height);
            if (!NSEqualPoints(panel.frame.origin, pos)) [panel setFrameOrigin:pos];
        }
        return true;
    }
}

static CGEventRef gg_trackpad_drag_tap_cb(CGEventTapProxy proxy, CGEventType type, CGEventRef event,
                                          void *refcon) {
    (void)proxy;
    (void)refcon;
    if (type == kCGEventTapDisabledByTimeout || type == kCGEventTapDisabledByUserInput) {
        if (g_trackpad_capture_active && g_trackpad_drag_tap != NULL) {
            CGEventTapEnable(g_trackpad_drag_tap, true);
        }
        return event;
    }
    if (event == NULL) return event;
    if (CGEventGetIntegerValueField(event, kCGEventSourceUserData) == GG_PASS_USER_DATA) {
        return event;
    }
    if (!g_trackpad_capture_active) {
        if (g_trackpad_drag_tap != NULL) {
            CGEventTapEnable(g_trackpad_drag_tap, false);
        }
        return event;
    }

    if (type == kCGEventLeftMouseDragged) {
        CGPoint pt = CGEventGetLocation(event);
        uint8_t isTouch = gg_cgevent_is_touch_or_tablet(event);
        double dx = 0.0;
        double dy = 0.0;
        if (isTouch || g_trackpad_detected_abs_hid) {
            isTouch = 1;
            dx = pt.x - g_trackpad_last_abs_pt.x;
            dy = pt.y - g_trackpad_last_abs_pt.y;
            g_trackpad_last_abs_pt = pt;
        } else {
            double rawDx = CGEventGetDoubleValueField(event, kCGMouseEventDeltaX);
            double rawDy = CGEventGetDoubleValueField(event, kCGMouseEventDeltaY);
            double rawStep = hypot(rawDx, rawDy);
            double distToLastFinger =
                hypot(pt.x - g_trackpad_last_abs_pt.x, pt.y - g_trackpad_last_abs_pt.y);
            double warpSpan = hypot(g_trackpad_expected_cursor_pt.x - g_trackpad_last_abs_pt.x,
                                    g_trackpad_expected_cursor_pt.y - g_trackpad_last_abs_pt.y);
            if (warpSpan > 120.0 && rawStep > 120.0 && distToLastFinger < 80.0) {
                // 通用 USB HID 绝对坐标触控屏（subtype == 0，但 warp 后下一帧直接跳回手指物理屏幕坐标）
                g_trackpad_detected_abs_hid = true;
                isTouch = 1;
                dx = pt.x - g_trackpad_last_abs_pt.x;
                dy = pt.y - g_trackpad_last_abs_pt.y;
                g_trackpad_last_abs_pt = pt;
            } else {
                dx = rawDx;
                dy = rawDy;
            }
        }

        // Some absolute HID drivers have already moved the display cursor before
        // the event reaches this tap. Dropping the drag alone cannot undo that.
        if (isTouch && !CGPointEqualToPoint(pt, g_trackpad_expected_cursor_pt)) {
            CGWarpMouseCursorPosition(g_trackpad_expected_cursor_pt);
        }
        if (fabs(dx) > 1e-5 || fabs(dy) > 1e-5) {
            GgMacRawEvent ev = {0};
            ev.kind = GG_EV_MOUSE_DRAGGED;
            ev.role = g_trackpad_capture_role;
            ev.win_id = g_trackpad_capture_win_id;
            ev.global_x = isTouch ? pt.x : g_trackpad_expected_cursor_pt.x;
            ev.global_y = isTouch ? pt.y : g_trackpad_expected_cursor_pt.y;
            ev.delta_x = dx;
            ev.delta_y = dy;
            ev.flags = isTouch;
            gg_rust_push_macos_event(ev);
            gg_post_wakeup_event();
        }
        // 拦截物理拖拽事件，彻底避免触控屏硬件光标跳回触控板以及 GGPanel 与底层窗口争抢光标形状
        return NULL;
    }

    if (type == kCGEventLeftMouseUp) {
        CGPoint keepPt = g_trackpad_expected_cursor_pt;
        uint32_t role = g_trackpad_capture_role;
        uint64_t winId = g_trackpad_capture_win_id;
        g_trackpad_capture_active = false;
        if (g_trackpad_drag_tap != NULL) {
            CGEventTapEnable(g_trackpad_drag_tap, false);
        }
        g_suppress_next_view_mouse_up_win_id = winId;

        GgMacRawEvent upEv = {0};
        upEv.kind = GG_EV_MOUSE_UP;
        upEv.role = role;
        upEv.win_id = winId;
        upEv.global_x = keepPt.x;
        upEv.global_y = keepPt.y;
        upEv.flags = gg_cgevent_is_touch_or_tablet(event);
        gg_rust_push_macos_event(upEv);
        gg_post_wakeup_event();
        gg_flush_deferred_context_notify_soon();

        CGEventSetLocation(event, keepPt);
        CGEventSetIntegerValueField(event, kCGEventSourceUserData, GG_PASS_USER_DATA);
        return event;
    }

    return event;
}

bool gg_macos_begin_trackpad_capture(uint32_t role, uint64_t win_id, double start_gx,
                                     double start_gy, double target_x, double target_y) {
    @autoreleasepool {
        if (!AXIsProcessTrusted()) {
            return false;
        }
        (void)gg_get_event_source();
        CGPoint targetPt = gg_clamp_to_displays(target_x, target_y);
        g_trackpad_detected_abs_hid = false;
        g_trackpad_capture_role = role;
        g_trackpad_capture_win_id = win_id;
        g_trackpad_last_abs_pt = CGPointMake(start_gx, start_gy);
        g_trackpad_expected_cursor_pt = targetPt;

        if (g_trackpad_drag_tap == NULL) {
            CGEventMask mask =
                CGEventMaskBit(kCGEventLeftMouseDragged) | CGEventMaskBit(kCGEventLeftMouseUp);
            g_trackpad_drag_tap =
                CGEventTapCreate(kCGHIDEventTap, kCGHeadInsertEventTap, kCGEventTapOptionDefault,
                                 mask, gg_trackpad_drag_tap_cb, NULL);
            if (g_trackpad_drag_tap != NULL) {
                g_trackpad_drag_tap_source =
                    CFMachPortCreateRunLoopSource(kCFAllocatorDefault, g_trackpad_drag_tap, 0);
                if (g_trackpad_drag_tap_source != NULL) {
                    CFRunLoopAddSource(CFRunLoopGetMain(), g_trackpad_drag_tap_source,
                                       kCFRunLoopCommonModes);
                }
            }
        }
        if (!g_trackpad_drag_tap || !g_trackpad_drag_tap_source) return false;
        CGEventTapEnable(g_trackpad_drag_tap, true);
        if (!CGEventTapIsEnabled(g_trackpad_drag_tap) ||
            CGAssociateMouseAndMouseCursorPosition(false) != kCGErrorSuccess) {
            CGEventTapEnable(g_trackpad_drag_tap, false);
            return false;
        }
        g_trackpad_capture_active = true;
        CGWarpMouseCursorPosition(targetPt);
        return true;
    }
}

void gg_macos_end_trackpad_capture(void) {
    g_trackpad_capture_active = false;
    g_trackpad_detected_abs_hid = false;
    if (g_trackpad_drag_tap != NULL) {
        CGEventTapEnable(g_trackpad_drag_tap, false);
    }
    CGAssociateMouseAndMouseCursorPosition(true);
    // The up event's location and the actual cursor are separate on absolute
    // devices. Restore after queued drags have updated the final target.
    CGWarpMouseCursorPosition(g_trackpad_expected_cursor_pt);
}

void gg_macos_set_mouse_associated(bool associated) {
    if (associated && g_trackpad_capture_active) {
        g_trackpad_capture_active = false;
        g_trackpad_detected_abs_hid = false;
        if (g_trackpad_drag_tap != NULL) {
            CGEventTapEnable(g_trackpad_drag_tap, false);
        }
    }
    CGAssociateMouseAndMouseCursorPosition(associated ? true : false);
}

void gg_macos_warp_cursor(double x, double y) {
    if (!AXIsProcessTrusted()) return;
    (void)gg_get_event_source();
    CGPoint pt = gg_clamp_to_displays(x, y);
    g_trackpad_expected_cursor_pt = pt;
    CGWarpMouseCursorPosition(pt);
}

static CGEventFlags gg_sanitize_virtual_mod_flags(uint64_t cg_flags) {
    CGEventFlags mask = kCGEventFlagMaskShift | kCGEventFlagMaskControl |
                        kCGEventFlagMaskAlternate | kCGEventFlagMaskCommand |
                        kCGEventFlagMaskAlphaShift | kCGEventFlagMaskSecondaryFn |
                        (CGEventFlags)0x0000FFFFULL;
    return ((CGEventFlags)cg_flags) & mask;
}

void gg_macos_move_mouse(double *inout_x, double *inout_y, bool left_down, uint64_t cg_flags) {
    if (!inout_x || !inout_y) return;
    if (!AXIsProcessTrusted()) return;
    CGPoint pt = gg_clamp_to_displays(*inout_x, *inout_y);
    *inout_x = pt.x;
    *inout_y = pt.y;
    g_trackpad_expected_cursor_pt = pt;

    CGEventType evType = left_down ? kCGEventLeftMouseDragged : kCGEventMouseMoved;
    CGEventRef ev = CGEventCreateMouseEvent(gg_get_event_source(), evType, pt, kCGMouseButtonLeft);
    if (ev != NULL) {
        CGEventSetIntegerValueField(ev, kCGEventSourceUserData, GG_PASS_USER_DATA);
        CGEventFlags vkMods = gg_sanitize_virtual_mod_flags(cg_flags);
        if (vkMods != 0) {
            CGEventFlags hwMods = CGEventSourceFlagsState(kCGEventSourceStateHIDSystemState) &
                                  (kCGEventFlagMaskShift | kCGEventFlagMaskControl |
                                   kCGEventFlagMaskAlternate | kCGEventFlagMaskCommand);
            CGEventSetFlags(ev, CGEventGetFlags(ev) | hwMods | vkMods);
        }
        CGEventPost(kCGHIDEventTap, ev);
        CFRelease(ev);
    }
}

void gg_macos_mouse_button(double x, double y, uint32_t btn, bool pressed, int64_t click_state,
                           uint64_t cg_flags) {
    CGPoint pt = gg_clamp_to_displays(x, y);
    g_trackpad_expected_cursor_pt = pt;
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
        CGEventSetIntegerValueField(ev, kCGEventSourceUserData, GG_PASS_USER_DATA);
        CGEventSetIntegerValueField(ev, kCGMouseEventClickState, click_state > 0 ? click_state : 1);
        CGEventFlags hwMods = CGEventSourceFlagsState(kCGEventSourceStateHIDSystemState) &
                              (kCGEventFlagMaskShift | kCGEventFlagMaskControl |
                               kCGEventFlagMaskAlternate | kCGEventFlagMaskCommand);
        CGEventFlags vkMods = gg_sanitize_virtual_mod_flags(cg_flags);
        CGEventFlags mergedFlags = CGEventGetFlags(ev) | hwMods | vkMods;
        if (g_finder_multiselect_enabled && btn == 0 && gg_frontmost_is_finder() &&
            !gg_point_in_live_panels(pt) && !gg_point_in_frontmost_finder_titlebar(pt)) {
            mergedFlags |= kCGEventFlagMaskCommand;
        }
        CGEventSetFlags(ev, mergedFlags);
        CGEventPost(kCGHIDEventTap, ev);
        CFRelease(ev);
        if (!gg_point_in_live_panels(pt)) {
            g_last_ext_click_x = pt.x;
            g_last_ext_click_y = pt.y;
            g_last_ext_click_is_touch = 0;
            g_last_click_valid = true;
            g_ext_click_seq++;
            gg_schedule_context_notify(48);
        }
    }
}

void gg_macos_scroll_pixel(int32_t wheel_y, int32_t wheel_x, uint64_t cg_flags) {
    if (wheel_y == 0 && wheel_x == 0) return;
    CGEventRef ev = CGEventCreateScrollWheelEvent(
        gg_get_event_source(), kCGScrollEventUnitPixel, 2, wheel_y, wheel_x);
    if (ev != NULL) {
        CGEventSetIntegerValueField(ev, kCGEventSourceUserData, GG_PASS_USER_DATA);
        CGEventSetIntegerValueField(ev, kCGScrollWheelEventIsContinuous, 1);
        CGEventFlags vkMods = gg_sanitize_virtual_mod_flags(cg_flags);
        if (vkMods != 0) {
            CGEventFlags hwMods = CGEventSourceFlagsState(kCGEventSourceStateHIDSystemState) &
                                  (kCGEventFlagMaskShift | kCGEventFlagMaskControl |
                                   kCGEventFlagMaskAlternate | kCGEventFlagMaskCommand);
            CGEventSetFlags(ev, CGEventGetFlags(ev) | hwMods | vkMods);
        }
        CGEventPost(kCGHIDEventTap, ev);
        CFRelease(ev);
    }
}

static CGEventRef gg_media_key_event(uint16_t key, bool down, bool is_repeat, uint64_t cg_flags) {
    // NX_SUBTYPE_AUX_CONTROL_BUTTONS 的 data1 高 16 位为 NX_KEYTYPE，低位为按键状态和连发位。
    NSInteger state = ((down ? NX_KEYDOWN : NX_KEYUP) << 8) | (down && is_repeat ? 1 : 0);
    NSEventModifierFlags mods = cg_flags & (NSEventModifierFlagShift | NSEventModifierFlagControl |
                                           NSEventModifierFlagOption | NSEventModifierFlagCommand);
    NSEvent *event = [NSEvent otherEventWithType:NSEventTypeSystemDefined
                                        location:NSZeroPoint
                                   modifierFlags:mods | state
                                       timestamp:NSProcessInfo.processInfo.systemUptime
                                    windowNumber:0
                                         context:nil
                                         subtype:NX_SUBTYPE_AUX_CONTROL_BUTTONS
                                           data1:((NSInteger)key << 16) | state
                                           data2:-1];
    CGEventRef cg = event.CGEvent;
    if (cg) CGEventSetSource(cg, gg_get_event_source());
    return cg;
}

void gg_macos_media_key_event(uint16_t key, bool down, bool is_repeat, uint64_t cg_flags) {
    @autoreleasepool {
        CGEventRef cg = gg_media_key_event(key, down, is_repeat, cg_flags);
        if (cg) CGEventPost(kCGHIDEventTap, cg);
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
    if (!down && !is_modifier) {
        g_last_click_valid = false;
        if (cg_keycode == 0x24 || cg_keycode == 0x4C) {
            gg_schedule_context_notify_with_settle(45, 180);
        } else {
            gg_schedule_context_notify(48);
        }
    }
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

        AXUIElementRef axApp = gg_create_ax_app_with_timeout(pid, GG_AX_ACTION_TIMEOUT_SEC);
        if (axApp == NULL) return false;

        CFTypeRef axWin = NULL;
        AXError err = AXUIElementCopyAttributeValue(axApp, kAXFocusedWindowAttribute, &axWin);
        CFRelease(axApp);
        if (err != kAXErrorSuccess || axWin == NULL) {
            return false;
        }
        AXUIElementSetMessagingTimeout((AXUIElementRef)axWin, GG_AX_ACTION_TIMEOUT_SEC);

        CFTypeRef closeBtn = NULL;
        err = AXUIElementCopyAttributeValue((AXUIElementRef)axWin, kAXCloseButtonAttribute, &closeBtn);
        CFRelease(axWin);
        if (err != kAXErrorSuccess || closeBtn == NULL) {
            return false;
        }
        AXUIElementSetMessagingTimeout((AXUIElementRef)closeBtn, GG_AX_ACTION_TIMEOUT_SEC);

        AXError pressErr = AXUIElementPerformAction((AXUIElementRef)closeBtn, kAXPressAction);
        CFRelease(closeBtn);
        return pressErr == kAXErrorSuccess;
    }
}

typedef struct {
    int64_t change_count;
    uint64_t escape_seq;
    bool picker_running;
    bool new_image;
} GgMacScreenshotStatus;

// 只检查剪贴板的版本与类型，不读取截图，也不需要屏幕录制权限。
static GgMacScreenshotStatus gg_screenshot_status(NSPasteboard *pb, int64_t previous_count) {
    GgMacScreenshotStatus status = {.change_count = pb.changeCount, .escape_seq = g_escape_seq};
    if (previous_count < 0) return status;
    status.picker_running = [NSRunningApplication
        runningApplicationsWithBundleIdentifier:@"com.apple.screencaptureui"].count > 0;
    status.new_image = status.change_count != previous_count &&
                       [pb canReadItemWithDataConformingToTypes:@[@"public.image"]];
    return status;
}

GgMacScreenshotStatus gg_macos_screenshot_status(int64_t previous_count) {
    @autoreleasepool {
        return gg_screenshot_status(NSPasteboard.generalPasteboard, previous_count);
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
        const size_t maxBytes = 16 * 1024 * 1024;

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

void gg_macos_open_accessibility_settings(void) {
    @autoreleasepool {
        NSDictionary *opts = @{(__bridge NSString *)kAXTrustedCheckOptionPrompt : @YES};
        AXIsProcessTrustedWithOptions((__bridge CFDictionaryRef)opts);
        NSURL *url = [NSURL
            URLWithString:@"x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility"];
        if (url != nil) {
            [[NSWorkspace sharedWorkspace] openURL:url];
        }
    }
}

bool gg_macos_clipboard_set_plain_utf8(const uint8_t *utf8_ptr, size_t utf8_len) {
    return gg_macos_clipboard_set_utf8(utf8_ptr, utf8_len) >= 0;
}

// ====================== 零按键泄漏 · 防输入法冲突文本上屏管线 ======================

static NSArray<NSDictionary<NSString *, NSData *> *> *g_t9_saved_clipboard = nil;
static uint64_t g_t9_clipboard_gen = 0;
static int64_t g_t9_last_change_count = -1;
static bool g_last_queried_secure_input = false;

bool gg_macos_is_secure_event_input_enabled(void) {
    return IsSecureEventInputEnabled() ? true : false;
}

static bool gg_macos_transient_paste(NSString *str) {
    NSPasteboard *pb = [NSPasteboard generalPasteboard];
    if (pb == nil) return false;

    // 仅在当前无未完成的连打还原任务时保存用户真实原剪贴板，彻底消除连打竞态覆盖
    if (g_t9_saved_clipboard == nil) {
        void *snap = gg_macos_clipboard_snapshot();
        if (snap != NULL) {
            g_t9_saved_clipboard =
                (__bridge_transfer NSArray<NSDictionary<NSString *, NSData *> *> *)snap;
        } else {
            g_t9_saved_clipboard = @[];
        }
    }

    NSPasteboardItem *item = [[NSPasteboardItem alloc] init];
    [item setString:str forType:NSPasteboardTypeString];
    NSData *empty = [NSData data];
    // 标准隐身标记：通知 Raycast / Maccy / Paste / Alfred / ClipGear 忽略此次临时上屏写入
    [item setData:empty forType:@"org.nspasteboard.TransientType"];
    [item setData:empty forType:@"org.nspasteboard.AutoGeneratedType"];

    [pb clearContents];
    if (![pb writeObjects:@[ item ]]) {
        if (![pb setString:str forType:NSPasteboardTypeString]) {
            return false;
        }
    }
    g_t9_last_change_count = (int64_t)pb.changeCount;

    usleep(10000);
    // 发送硬件级左 Command + V（带 Command 修饰键的事件 100% 绕过所有中英文输入法拦截，
    // 且通用于原生 Cocoa、Chromium/Electron、WebView、终端及微信/飞书等自绘输入框）
    const uint64_t cmdFlags = (uint64_t)kCGEventFlagMaskCommand | 0x00000008ULL;
    gg_macos_key_event(0x37, true, false, true, cmdFlags);
    gg_macos_key_event(0x09, true, false, false, cmdFlags);
    usleep(8000);
    gg_macos_key_event(0x09, false, false, false, cmdFlags);
    gg_macos_key_event(0x37, false, false, true, 0);
    // 留出目标应用主线程读取 NSPasteboard 的安全窗口，防止极速连击下一词时提前覆盖
    usleep(16000);

    uint64_t my_gen = ++g_t9_clipboard_gen;
    int64_t expected_cc = g_t9_last_change_count;
    dispatch_time_t when = dispatch_time(DISPATCH_TIME_NOW, (int64_t)(260 * NSEC_PER_MSEC));
    dispatch_after(when, dispatch_get_main_queue(), ^{
        @autoreleasepool {
            if (my_gen != g_t9_clipboard_gen) {
                return;
            }
            NSArray<NSDictionary<NSString *, NSData *> *> *saved = g_t9_saved_clipboard;
            g_t9_saved_clipboard = nil;
            NSPasteboard *curPb = [NSPasteboard generalPasteboard];
            if (expected_cc >= 0 && (int64_t)curPb.changeCount != expected_cc) {
                return;
            }
            if (saved == nil || saved.count == 0) {
                [curPb clearContents];
                return;
            }
            NSMutableArray<NSPasteboardItem *> *restoreItems =
                [NSMutableArray arrayWithCapacity:saved.count];
            for (NSDictionary<NSString *, NSData *> *dict in saved) {
                NSPasteboardItem *rItem = [[NSPasteboardItem alloc] init];
                for (NSString *type in dict) {
                    [rItem setData:dict[type] forType:type];
                }
                [restoreItems addObject:rItem];
            }
            if (restoreItems.count > 0) {
                [curPb clearContents];
                [curPb writeObjects:restoreItems];
            }
        }
    });
    gg_schedule_context_notify(48);
    return true;
}

bool gg_macos_commit_text_utf8(const uint8_t *utf8_ptr, size_t utf8_len) {
    if (!utf8_ptr || utf8_len == 0) return true;
    if (g_last_queried_secure_input || IsSecureEventInputEnabled()) {
        return false;
    }
    @autoreleasepool {
        NSString *str = [[NSString alloc] initWithBytes:utf8_ptr
                                                 length:utf8_len
                                               encoding:NSUTF8StringEncoding];
        if (str == nil || str.length == 0) return false;

        // 统一走单次快照防竞态 + TransientType 隐身标记的 Cmd+V 管线上屏：
        // 之前中文走 0xFF 非法哑键码 CGEventKeyboardSetUnicodeString 会被处于激活态的输入法
        // (IMKServer) 或 Chromium / Electron / 终端键盘路由直接丢弃导致无法上屏；
        // 统一走带 Command 修饰键的隐身粘贴可 100% 免疫任何输入法拦截并兼容全部桌面与终端应用。
        return gg_macos_transient_paste(str);
    }
}

void gg_macos_set_finder_multiselect(bool enabled) {
    @autoreleasepool {
        if (enabled && !AXIsProcessTrusted()) {
            return;
        }
        if (enabled) {
            if (g_multiselect_tap == NULL) {
                CGEventMask mask = CGEventMaskBit(kCGEventLeftMouseDown) |
                                   CGEventMaskBit(kCGEventLeftMouseDragged) |
                                   CGEventMaskBit(kCGEventLeftMouseUp);
                g_multiselect_tap = CGEventTapCreate(kCGSessionEventTap, kCGHeadInsertEventTap,
                                                     kCGEventTapOptionDefault, mask,
                                                     gg_multiselect_tap_cb, NULL);
                if (g_multiselect_tap != NULL) {
                    g_multiselect_tap_source =
                        CFMachPortCreateRunLoopSource(kCFAllocatorDefault, g_multiselect_tap, 0);
                    if (g_multiselect_tap_source != NULL) {
                        CFRunLoopAddSource(CFRunLoopGetMain(), g_multiselect_tap_source,
                                           kCFRunLoopCommonModes);
                    }
                }
            }
            if (g_multiselect_tap != NULL) {
                g_finder_multiselect_enabled = true;
                CGEventTapEnable(g_multiselect_tap, true);
            }
        } else {
            g_finder_multiselect_enabled = false;
            if (g_multiselect_tap != NULL) {
                CGEventTapEnable(g_multiselect_tap, false);
            }
        }
    }
}

bool gg_macos_get_finder_multiselect(void) {
    return g_finder_multiselect_enabled;
}

// ====================== AX 辅助查询与窗口分屏管理 ======================

static NSString *gg_ax_copy_string_attr(AXUIElementRef el, CFStringRef attr) {
    if (el == NULL) return nil;
    CFTypeRef val = NULL;
    if (AXUIElementCopyAttributeValue(el, attr, &val) != kAXErrorSuccess || val == NULL) {
        return nil;
    }
    NSString *res = nil;
    if (CFGetTypeID(val) == CFStringGetTypeID()) {
        res = [(__bridge NSString *)val copy];
    }
    CFRelease(val);
    return res;
}

static bool gg_ax_copy_bool_attr(AXUIElementRef el, CFStringRef attr, bool *outVal) {
    if (el == NULL) return false;
    CFTypeRef val = NULL;
    if (AXUIElementCopyAttributeValue(el, attr, &val) != kAXErrorSuccess || val == NULL) {
        return false;
    }
    bool ok = false;
    if (CFGetTypeID(val) == CFBooleanGetTypeID()) {
        if (outVal) *outVal = CFBooleanGetValue((CFBooleanRef)val);
        ok = true;
    }
    CFRelease(val);
    return ok;
}

static bool gg_ax_get_rect(AXUIElementRef el, CGRect *outRect) {
    if (el == NULL) return false;
    CFTypeRef posVal = NULL;
    CFTypeRef sizeVal = NULL;
    CGPoint pt = CGPointZero;
    CGSize sz = CGSizeZero;
    bool ok = false;
    if (AXUIElementCopyAttributeValue(el, kAXPositionAttribute, &posVal) == kAXErrorSuccess &&
        posVal != NULL) {
        if (CFGetTypeID(posVal) == AXValueGetTypeID()) {
            AXValueGetValue((AXValueRef)posVal, kAXValueCGPointType, &pt);
        }
        CFRelease(posVal);
        if (AXUIElementCopyAttributeValue(el, kAXSizeAttribute, &sizeVal) == kAXErrorSuccess &&
            sizeVal != NULL) {
            if (CFGetTypeID(sizeVal) == AXValueGetTypeID()) {
                AXValueGetValue((AXValueRef)sizeVal, kAXValueCGSizeType, &sz);
                ok = true;
            }
            CFRelease(sizeVal);
        }
    }
    if (ok && outRect) {
        *outRect = CGRectMake(pt.x, pt.y, sz.width, sz.height);
    }
    return ok;
}

static void gg_ax_set_rect(AXUIElementRef axWin, CGRect target) {
    if (axWin == NULL) return;
    CGPoint newPos = target.origin;
    CGSize newSize = target.size;
    AXValueRef s1 = AXValueCreate(kAXValueCGSizeType, &newSize);
    AXValueRef p1 = AXValueCreate(kAXValueCGPointType, &newPos);
    AXValueRef s2 = AXValueCreate(kAXValueCGSizeType, &newSize);
    if (s1) {
        AXUIElementSetAttributeValue(axWin, kAXSizeAttribute, s1);
        CFRelease(s1);
    }
    if (p1) {
        AXUIElementSetAttributeValue(axWin, kAXPositionAttribute, p1);
        CFRelease(p1);
    }
    if (s2) {
        AXUIElementSetAttributeValue(axWin, kAXSizeAttribute, s2);
        CFRelease(s2);
    }
}

static CGRect gg_screen_visible_ax_rect(NSScreen *screen) {
    double h0 = gg_primary_screen_height();
    NSRect vf = screen.visibleFrame;
    double ax_x = vf.origin.x;
    double ax_y = h0 - (vf.origin.y + vf.size.height);
    return CGRectMake(ax_x, ax_y, vf.size.width, vf.size.height);
}

static CGRect gg_screen_full_ax_rect(NSScreen *screen) {
    double h0 = gg_primary_screen_height();
    NSRect f = screen.frame;
    double ax_x = f.origin.x;
    double ax_y = h0 - (f.origin.y + f.size.height);
    return CGRectMake(ax_x, ax_y, f.size.width, f.size.height);
}

static NSUInteger gg_screen_index_for_ax_rect(CGRect winRect) {
    NSArray<NSScreen *> *screens = [NSScreen screens];
    if (screens.count == 0) return 0;
    CGPoint center = CGPointMake(CGRectGetMidX(winRect), CGRectGetMidY(winRect));
    for (NSUInteger i = 0; i < screens.count; i++) {
        CGRect sr = gg_screen_full_ax_rect(screens[i]);
        if (CGRectContainsPoint(sr, center)) {
            return i;
        }
    }
    // 回退找交集面积最大的屏幕
    CGFloat bestArea = -1.0;
    NSUInteger bestIdx = 0;
    for (NSUInteger i = 0; i < screens.count; i++) {
        CGRect sr = gg_screen_full_ax_rect(screens[i]);
        CGRect inter = CGRectIntersection(sr, winRect);
        CGFloat area = CGRectIsNull(inter) ? 0.0 : (inter.size.width * inter.size.height);
        if (area > bestArea) {
            bestArea = area;
            bestIdx = i;
        }
    }
    return bestIdx;
}

static bool gg_rect_is_nearly_equal(CGRect a, CGRect b, CGFloat tol) {
    return fabs(a.origin.x - b.origin.x) <= tol && fabs(a.origin.y - b.origin.y) <= tol &&
           fabs(a.size.width - b.size.width) <= tol && fabs(a.size.height - b.size.height) <= tol;
}

static uint64_t gg_fnv1a_hash_str(uint64_t seed, NSString *s) {
    uint64_t h = seed;
    if (s == nil) return h;
    const char *utf8 = s.UTF8String;
    if (!utf8) return h;
    while (*utf8) {
        h ^= (uint8_t)(*utf8++);
        h *= 1099511628211ULL;
    }
    return h;
}

static NSString *gg_window_frame_key(pid_t pid, AXUIElementRef axWin) {
    NSString *title = gg_ax_copy_string_attr(axWin, kAXTitleAttribute) ?: @"";
    return [NSString stringWithFormat:@"%d:%@", (int)pid, title];
}

static NSString *gg_ax_extract_file_url_path(AXUIElementRef el, int depth, NSString *fallbackDir) {
    if (el == NULL) return nil;
    CFTypeRef urlVal = NULL;
    if (AXUIElementCopyAttributeValue(el, kAXURLAttribute, &urlVal) == kAXErrorSuccess &&
        urlVal != NULL) {
        NSString *path = nil;
        if (CFGetTypeID(urlVal) == CFURLGetTypeID()) {
            NSURL *u = (__bridge NSURL *)urlVal;
            if (u.isFileURL) {
                path = u.path;
            }
        } else if (CFGetTypeID(urlVal) == CFStringGetTypeID()) {
            NSURL *u = [NSURL URLWithString:(__bridge NSString *)urlVal];
            if (u != nil && u.isFileURL) {
                path = u.path;
            }
        }
        CFRelease(urlVal);
        if (path.length > 0) {
            return path;
        }
    }
    if (fallbackDir.length > 0) {
        NSString *fname = gg_ax_copy_string_attr(el, CFSTR("AXFilename"));
        if (fname.length > 0 && ![fname containsString:@"/"]) {
            NSString *joined = [fallbackDir stringByAppendingPathComponent:fname];
            if ([[NSFileManager defaultManager] fileExistsAtPath:joined]) {
                return joined;
            }
        }
    }
    if (depth <= 0) {
        return nil;
    }
    CFTypeRef childrenVal = NULL;
    if (AXUIElementCopyAttributeValue(el, kAXChildrenAttribute, &childrenVal) == kAXErrorSuccess &&
        childrenVal != NULL) {
        NSString *found = nil;
        if (CFGetTypeID(childrenVal) == CFArrayGetTypeID()) {
            CFArrayRef arr = (CFArrayRef)childrenVal;
            CFIndex cnt = CFArrayGetCount(arr);
            CFIndex limit = cnt < 12 ? cnt : 12;
            for (CFIndex i = 0; i < limit; i++) {
                AXUIElementRef child = (AXUIElementRef)CFArrayGetValueAtIndex(arr, i);
                found = gg_ax_extract_file_url_path(child, depth - 1, fallbackDir);
                if (found.length > 0) {
                    break;
                }
            }
        }
        CFRelease(childrenVal);
        return found;
    }
    return nil;
}

static bool gg_ax_is_finder_sidebar(AXUIElementRef el) {
    if (el == NULL) return false;
    NSString *ident = (gg_ax_copy_string_attr(el, kAXIdentifierAttribute) ?: @"").lowercaseString;
    if ([ident containsString:@"sidebar"]) {
        return true;
    }
    NSString *desc = (gg_ax_copy_string_attr(el, kAXDescriptionAttribute) ?: @"").lowercaseString;
    if ([desc isEqualToString:@"sidebar"] || [desc isEqualToString:@"边栏"]) {
        return true;
    }
    return false;
}

static bool gg_ax_extract_selected_from_container(AXUIElementRef container,
                                                  NSString *fallbackDir,
                                                  NSMutableArray<NSString *> *outPaths,
                                                  NSMutableSet<NSString *> *seenPaths,
                                                  uint32_t *outTotalCount) {
    if (container == NULL || gg_ax_is_finder_sidebar(container)) return false;
    CFStringRef selAttrs[2] = {kAXSelectedChildrenAttribute, kAXSelectedRowsAttribute};
    for (int a = 0; a < 2; a++) {
        CFTypeRef arrVal = NULL;
        if (AXUIElementCopyAttributeValue(container, selAttrs[a], &arrVal) != kAXErrorSuccess ||
            arrVal == NULL) {
            continue;
        }
        bool extractedAny = false;
        if (CFGetTypeID(arrVal) == CFArrayGetTypeID()) {
            CFArrayRef arr = (CFArrayRef)arrVal;
            CFIndex cnt = CFArrayGetCount(arr);
            if (cnt > 0) {
                CFIndex maxInspect = cnt < 64 ? cnt : 64;
                for (CFIndex i = 0; i < maxInspect; i++) {
                    AXUIElementRef item = (AXUIElementRef)CFArrayGetValueAtIndex(arr, i);
                    NSString *p = gg_ax_extract_file_url_path(item, 4, fallbackDir);
                    if (p.length > 0) {
                        extractedAny = true;
                        if (![seenPaths containsObject:p]) {
                            [seenPaths addObject:p];
                            [outPaths addObject:p];
                        }
                    }
                }
                if (extractedAny) {
                    if (cnt > maxInspect) {
                        *outTotalCount = (uint32_t)cnt;
                    } else {
                        *outTotalCount = (uint32_t)outPaths.count;
                    }
                    CFRelease(arrVal);
                    return true;
                }
            }
        }
        CFRelease(arrVal);
    }
    return false;
}

static bool gg_ax_walk_finder_selection(AXUIElementRef node, int depth,
                                        NSString *fallbackDir,
                                        NSMutableArray<NSString *> *outPaths,
                                        NSMutableSet<NSString *> *seenPaths,
                                        uint32_t *outTotalCount) {
    if (node == NULL || depth < 0 || gg_ax_is_finder_sidebar(node)) return false;
    NSString *role = gg_ax_copy_string_attr(node, kAXRoleAttribute) ?: @"";

    // 分栏视图 (AXBrowser) 存在多列历史路径高亮：必须从最右侧活动列往左逆序查找最新选中项
    if ([role isEqualToString:@"AXBrowser"]) {
        CFTypeRef colsVal = NULL;
        if (AXUIElementCopyAttributeValue(node, CFSTR("AXColumns"), &colsVal) != kAXErrorSuccess ||
            colsVal == NULL) {
            AXUIElementCopyAttributeValue(node, kAXChildrenAttribute, &colsVal);
        }
        bool foundInBrowser = false;
        if (colsVal != NULL) {
            if (CFGetTypeID(colsVal) == CFArrayGetTypeID()) {
                CFArrayRef cols = (CFArrayRef)colsVal;
                CFIndex cnt = CFArrayGetCount(cols);
                for (CFIndex i = cnt - 1; i >= 0; i--) {
                    AXUIElementRef col = (AXUIElementRef)CFArrayGetValueAtIndex(cols, i);
                    if (gg_ax_walk_finder_selection(col, 4, fallbackDir, outPaths, seenPaths,
                                                    outTotalCount)) {
                        foundInBrowser = true;
                        break;
                    }
                }
            }
            CFRelease(colsVal);
        }
        return foundInBrowser;
    }

    if (gg_ax_extract_selected_from_container(node, fallbackDir, outPaths, seenPaths,
                                              outTotalCount)) {
        return true;
    }

    if (depth == 0) return false;

    CFTypeRef childrenVal = NULL;
    if (AXUIElementCopyAttributeValue(node, kAXChildrenAttribute, &childrenVal) == kAXErrorSuccess &&
        childrenVal != NULL) {
        bool found = false;
        if (CFGetTypeID(childrenVal) == CFArrayGetTypeID()) {
            CFArrayRef arr = (CFArrayRef)childrenVal;
            CFIndex cnt = CFArrayGetCount(arr);
            // AXSplitGroup 左栏是 Finder 边栏，右/中栏才是主文件区：逆序遍历确保优先命中主文件列表而非边栏高亮目录
            if ([role isEqualToString:@"AXSplitGroup"]) {
                for (CFIndex i = cnt - 1; i >= 0; i--) {
                    AXUIElementRef child = (AXUIElementRef)CFArrayGetValueAtIndex(arr, i);
                    if (gg_ax_walk_finder_selection(child, depth - 1, fallbackDir, outPaths,
                                                    seenPaths, outTotalCount)) {
                        found = true;
                        break;
                    }
                }
            } else {
                CFIndex limit = cnt < 32 ? cnt : 32;
                for (CFIndex i = 0; i < limit; i++) {
                    AXUIElementRef child = (AXUIElementRef)CFArrayGetValueAtIndex(arr, i);
                    if (gg_ax_walk_finder_selection(child, depth - 1, fallbackDir, outPaths,
                                                    seenPaths, outTotalCount)) {
                        found = true;
                        break;
                    }
                }
            }
        }
        CFRelease(childrenVal);
        if (found) return true;
    }
    return false;
}

static NSString *gg_ax_finder_window_dir(AXUIElementRef axWin) {
    if (axWin == NULL) return nil;
    NSString *docStr = gg_ax_copy_string_attr(axWin, kAXDocumentAttribute);
    if (docStr.length > 0) {
        NSURL *u = [NSURL URLWithString:docStr];
        if (u != nil && u.isFileURL && u.path.length > 0) {
            return u.path;
        }
    }
    CFTypeRef proxyVal = NULL;
    if (AXUIElementCopyAttributeValue(axWin, CFSTR("AXProxy"), &proxyVal) == kAXErrorSuccess &&
        proxyVal != NULL) {
        NSString *p = gg_ax_extract_file_url_path((AXUIElementRef)proxyVal, 0, nil);
        CFRelease(proxyVal);
        if (p.length > 0) {
            return p;
        }
    }
    return nil;
}

static bool gg_evaluate_click_hits_window_chrome(pid_t frontPid, AXUIElementRef focusedWin,
                                                 CGRect winRect) {
    if (!g_last_click_valid || g_ax_system_wide == NULL || focusedWin == NULL) {
        return false;
    }
    if (winRect.size.width < 60.0 || winRect.size.height < 40.0) {
        return false;
    }
    double gx = g_last_ext_click_x;
    double gy = g_last_ext_click_y;
    if (!CGRectContainsPoint(winRect, CGPointMake(gx, gy))) {
        return false;
    }
    // 标题栏与统一工具栏区域位于窗口顶部 58pt 以内
    double relY = gy - winRect.origin.y;
    if (relY < 0.0 || relY > 58.0) {
        return false;
    }

    AXUIElementRef hitEl = NULL;
    if (AXUIElementCopyElementAtPosition(g_ax_system_wide, (float)gx, (float)gy, &hitEl) !=
            kAXErrorSuccess ||
        hitEl == NULL) {
        return false;
    }

    pid_t hitPid = 0;
    AXUIElementGetPid(hitEl, &hitPid);
    if (hitPid != frontPid) {
        CFRelease(hitEl);
        return false;
    }

    // 自底向上遍历到 AXWindow：若命中任何交互按钮、标签页、输入框或内容列表，则不是标题栏空白区
    bool reachedWindow = false;
    bool hitInteractiveOrContent = false;
    AXUIElementRef cur = (AXUIElementRef)CFRetain(hitEl);
    CFRelease(hitEl);

    for (int step = 0; step < 12 && cur != NULL; step++) {
        NSString *role = gg_ax_copy_string_attr(cur, kAXRoleAttribute) ?: @"";
        if ([role isEqualToString:@"AXWindow"]) {
            reachedWindow = true;
            CFRelease(cur);
            cur = NULL;
            break;
        }
        if ([role isEqualToString:@"AXScrollArea"] || [role isEqualToString:@"AXOutline"] ||
            [role isEqualToString:@"AXList"] || [role isEqualToString:@"AXBrowser"] ||
            [role isEqualToString:@"AXTable"] || [role isEqualToString:@"AXWebArea"] ||
            [role isEqualToString:@"AXTextArea"] || [role isEqualToString:@"AXLayoutArea"] ||
            [role isEqualToString:@"AXButton"] || [role isEqualToString:@"AXRadioButton"] ||
            [role isEqualToString:@"AXCheckBox"] || [role isEqualToString:@"AXPopUpButton"] ||
            [role isEqualToString:@"AXMenuButton"] || [role isEqualToString:@"AXTextField"] ||
            [role isEqualToString:@"AXSearchField"] || [role isEqualToString:@"AXComboBox"] ||
            [role isEqualToString:@"AXTabGroup"] || [role isEqualToString:@"AXSegmentedControl"] ||
            [role isEqualToString:@"AXSlider"] || [role isEqualToString:@"AXLink"] ||
            [role isEqualToString:@"AXMenuItem"] || [role isEqualToString:@"AXRow"] ||
            [role isEqualToString:@"AXCell"]) {
            hitInteractiveOrContent = true;
            CFRelease(cur);
            cur = NULL;
            break;
        }
        CFTypeRef parentVal = NULL;
        if (AXUIElementCopyAttributeValue(cur, kAXParentAttribute, &parentVal) == kAXErrorSuccess &&
            parentVal != NULL) {
            CFRelease(cur);
            cur = (AXUIElementRef)parentVal;
        } else {
            CFRelease(cur);
            cur = NULL;
        }
    }
    if (cur != NULL) {
        CFRelease(cur);
    }

    return reachedWindow && !hitInteractiveOrContent;
}

static NSString *gg_sanitize_no_nul(NSString *s) {
    if (s == nil || s.length == 0) return @"";
    return [s stringByReplacingOccurrencesOfString:@"\0" withString:@" "];
}

static bool gg_ax_bounds_for_marker_range(AXUIElementRef el, CFTypeRef markerRange, CGRect *outRect) {
    if (el == NULL || markerRange == NULL || outRect == NULL) return false;
    CFTypeRef boundsVal = NULL;
    if (AXUIElementCopyParameterizedAttributeValue(
            el, CFSTR("AXBoundsForTextMarkerRange"), markerRange, &boundsVal) == kAXErrorSuccess &&
        boundsVal != NULL) {
        CGRect r = CGRectZero;
        bool ok = (CFGetTypeID(boundsVal) == AXValueGetTypeID()) &&
                  AXValueGetValue((AXValueRef)boundsVal, kAXValueCGRectType, &r) &&
                  r.size.height > 1.0 && (r.size.width >= 0.0) &&
                  isfinite(r.origin.x) && isfinite(r.origin.y);
        CFRelease(boundsVal);
        if (ok && (fabs(r.origin.x) > 0.5 || fabs(r.origin.y) > 0.5)) {
            *outRect = r;
            return true;
        }
    }
    return false;
}

static bool gg_ax_single_char_marker_bounds(AXUIElementRef el, CFTypeRef marker, bool forward,
                                            CGRect *outRect) {
    if (el == NULL || marker == NULL || outRect == NULL) return false;
    CFStringRef stepAttr =
        forward ? CFSTR("AXNextTextMarkerForTextMarker") : CFSTR("AXPreviousTextMarkerForTextMarker");
    CFTypeRef adjMarker = NULL;
    if (AXUIElementCopyParameterizedAttributeValue(el, stepAttr, marker, &adjMarker) !=
            kAXErrorSuccess ||
        adjMarker == NULL) {
        return false;
    }
    NSArray *pair = @[ (__bridge id)marker, (__bridge id)adjMarker ];
    CFTypeRef subRange = NULL;
    bool ok = false;
    if (AXUIElementCopyParameterizedAttributeValue(
            el, CFSTR("AXTextMarkerRangeForUnorderedTextMarkers"), (__bridge CFTypeRef)pair,
            &subRange) == kAXErrorSuccess &&
        subRange != NULL) {
        ok = gg_ax_bounds_for_marker_range(el, subRange, outRect);
        CFRelease(subRange);
    }
    CFRelease(adjMarker);
    return ok;
}

static void gg_ax_extract_selection_on_element(AXUIElementRef startEl, NSString **inoutText,
                                               bool *outHasBounds, CGRect *outStartRect,
                                               CGRect *outEndRect) {
    if (startEl == NULL) return;
    AXUIElementRef cur = (AXUIElementRef)CFRetain(startEl);
    for (int depth = 0; depth < 4 && cur != NULL; depth++) {
        // 1. 标准 Cocoa / Chromium kAXSelectedTextAttribute + kAXSelectedTextRangeAttribute
        if (*inoutText == nil || (*inoutText).length == 0) {
            NSString *raw = gg_ax_copy_string_attr(cur, kAXSelectedTextAttribute);
            if (raw != nil) {
                NSString *tr = [raw
                    stringByTrimmingCharactersInSet:[NSCharacterSet
                                                        whitespaceAndNewlineCharacterSet]];
                if (tr.length > 0) {
                    *inoutText = tr.length > 240 ? [tr substringToIndex:240] : tr;
                }
            }
        }
        if (!(*outHasBounds)) {
            CFTypeRef rngVal = NULL;
            if (AXUIElementCopyAttributeValue(cur, kAXSelectedTextRangeAttribute, &rngVal) ==
                    kAXErrorSuccess &&
                rngVal != NULL) {
                CFRange rng = CFRangeMake(0, 0);
                if (CFGetTypeID(rngVal) == AXValueGetTypeID() &&
                    AXValueGetValue((AXValueRef)rngVal, kAXValueCFRangeType, &rng) &&
                    rng.length > 0 && rng.location >= 0) {
                    CFRange r0 = CFRangeMake(rng.location, 1);
                    CFRange r1 = CFRangeMake(rng.location + rng.length - 1, 1);
                    AXValueRef v0 = AXValueCreate(kAXValueCFRangeType, &r0);
                    AXValueRef v1 = AXValueCreate(kAXValueCFRangeType, &r1);
                    CFTypeRef b0 = NULL, b1 = NULL;
                    CGRect rect0 = CGRectZero, rect1 = CGRectZero;
                    bool ok0 = false, ok1 = false;
                    if (v0 != NULL) {
                        if (AXUIElementCopyParameterizedAttributeValue(
                                cur, kAXBoundsForRangeParameterizedAttribute, v0, &b0) ==
                                kAXErrorSuccess &&
                            b0 != NULL) {
                            ok0 = (CFGetTypeID(b0) == AXValueGetTypeID()) &&
                                  AXValueGetValue((AXValueRef)b0, kAXValueCGRectType, &rect0) &&
                                  rect0.size.height > 1.0 &&
                                  (fabs(rect0.origin.x) > 0.5 || fabs(rect0.origin.y) > 0.5);
                            CFRelease(b0);
                        }
                        CFRelease(v0);
                    }
                    if (v1 != NULL) {
                        if (AXUIElementCopyParameterizedAttributeValue(
                                cur, kAXBoundsForRangeParameterizedAttribute, v1, &b1) ==
                                kAXErrorSuccess &&
                            b1 != NULL) {
                            ok1 = (CFGetTypeID(b1) == AXValueGetTypeID()) &&
                                  AXValueGetValue((AXValueRef)b1, kAXValueCGRectType, &rect1) &&
                                  rect1.size.height > 1.0 &&
                                  (fabs(rect1.origin.x) > 0.5 || fabs(rect1.origin.y) > 0.5);
                            CFRelease(b1);
                        }
                        CFRelease(v1);
                    }
                    if (ok0 && ok1) {
                        *outStartRect = rect0;
                        *outEndRect = rect1;
                        *outHasBounds = true;
                    }
                }
                CFRelease(rngVal);
            }
        }

        // 2. WebKit / Safari / Chromium AXSelectedTextMarkerRange (覆盖网页正文选区与首尾精确字符坐标)
        if ((*inoutText == nil || (*inoutText).length == 0) || !(*outHasBounds)) {
            CFTypeRef markerRange = NULL;
            if (AXUIElementCopyAttributeValue(cur, CFSTR("AXSelectedTextMarkerRange"),
                                              &markerRange) == kAXErrorSuccess &&
                markerRange != NULL) {
                if (*inoutText == nil || (*inoutText).length == 0) {
                    CFTypeRef strVal = NULL;
                    if (AXUIElementCopyParameterizedAttributeValue(
                            cur, CFSTR("AXStringForTextMarkerRange"), markerRange, &strVal) ==
                            kAXErrorSuccess &&
                        strVal != NULL) {
                        if (CFGetTypeID(strVal) == CFStringGetTypeID()) {
                            NSString *tr = [(__bridge NSString *)strVal
                                stringByTrimmingCharactersInSet:
                                    [NSCharacterSet whitespaceAndNewlineCharacterSet]];
                            if (tr.length > 0) {
                                *inoutText = tr.length > 240 ? [tr substringToIndex:240] : tr;
                            }
                        }
                        CFRelease(strVal);
                    }
                }
                if (!(*outHasBounds) && (*inoutText != nil && (*inoutText).length > 0)) {
                    CFTypeRef mStart = NULL, mEnd = NULL;
                    CGRect rs = CGRectZero, re = CGRectZero;
                    bool gotS = false, gotE = false;
                    if (AXUIElementCopyParameterizedAttributeValue(
                            cur, CFSTR("AXStartTextMarkerForTextMarkerRange"), markerRange,
                            &mStart) == kAXErrorSuccess &&
                        mStart != NULL) {
                        gotS = gg_ax_single_char_marker_bounds(cur, mStart, true, &rs);
                        CFRelease(mStart);
                    }
                    if (AXUIElementCopyParameterizedAttributeValue(
                            cur, CFSTR("AXEndTextMarkerForTextMarkerRange"), markerRange,
                            &mEnd) == kAXErrorSuccess &&
                        mEnd != NULL) {
                        gotE = gg_ax_single_char_marker_bounds(cur, mEnd, false, &re);
                        CFRelease(mEnd);
                    }
                    if (gotS && gotE) {
                        *outStartRect = rs;
                        *outEndRect = re;
                        *outHasBounds = true;
                    } else {
                        CGRect fullR = CGRectZero;
                        if (gg_ax_bounds_for_marker_range(cur, markerRange, &fullR)) {
                            CGFloat lh = fmin(fmax(fullR.size.height, 14.0), 24.0);
                            *outStartRect = CGRectMake(CGRectGetMinX(fullR), CGRectGetMinY(fullR),
                                                       4.0, lh);
                            *outEndRect = CGRectMake(fmax(CGRectGetMaxX(fullR) - 4.0, CGRectGetMinX(fullR)),
                                                     CGRectGetMaxY(fullR) - lh, 4.0, lh);
                            *outHasBounds = true;
                        }
                    }
                }
                CFRelease(markerRange);
            }
        }

        if ((*inoutText != nil && (*inoutText).length > 0) && *outHasBounds) {
            break;
        }
        NSString *cRole = gg_ax_copy_string_attr(cur, kAXRoleAttribute) ?: @"";
        if ([cRole isEqualToString:@"AXWindow"]) {
            break;
        }
        CFTypeRef pVal = NULL;
        if (AXUIElementCopyAttributeValue(cur, kAXParentAttribute, &pVal) == kAXErrorSuccess &&
            pVal != NULL) {
            CFRelease(cur);
            cur = (AXUIElementRef)pVal;
        } else {
            break;
        }
    }
    if (cur != NULL) {
        CFRelease(cur);
    }
}

static bool gg_ax_is_secure_text_field_hierarchy(AXUIElementRef focusedEl, NSString *focusedRole,
                                                 NSString *focusedSubrole, AXError *outBusyErr) {
    if ([focusedRole isEqualToString:@"AXSecureTextField"] ||
        [focusedSubrole isEqualToString:@"AXSecureTextField"]) {
        return true;
    }
    if (focusedEl == NULL) {
        return false;
    }
    // 向上最多回溯 2 层父包装节点，兼容 WebKit / Chromium / Electron 密码框外层包装节点
    AXUIElementRef cur = (AXUIElementRef)CFRetain(focusedEl);
    bool foundSecure = false;
    for (int up = 0; up < 2 && cur != NULL; up++) {
        CFTypeRef pVal = NULL;
        AXError pErr = AXUIElementCopyAttributeValue(cur, kAXParentAttribute, &pVal);
        CFRelease(cur);
        cur = NULL;
        if (pErr == kAXErrorCannotComplete && outBusyErr != NULL) {
            *outBusyErr = pErr;
        }
        if (pErr != kAXErrorSuccess || pVal == NULL) {
            break;
        }
        cur = (AXUIElementRef)pVal;

        CFTypeRef rVal = NULL;
        AXError rErr = AXUIElementCopyAttributeValue(cur, kAXRoleAttribute, &rVal);
        if (rErr == kAXErrorCannotComplete && outBusyErr != NULL) {
            *outBusyErr = rErr;
        }
        NSString *pRole = @"";
        if (rErr == kAXErrorSuccess && rVal != NULL) {
            if (CFGetTypeID(rVal) == CFStringGetTypeID()) {
                pRole = [(__bridge NSString *)rVal copy];
            }
            CFRelease(rVal);
        } else if (rVal != NULL) {
            CFRelease(rVal);
        }
        if ([pRole isEqualToString:@"AXWindow"] || [pRole isEqualToString:@"AXApplication"]) {
            break;
        }

        CFTypeRef srVal = NULL;
        AXError srErr = AXUIElementCopyAttributeValue(cur, kAXSubroleAttribute, &srVal);
        if (srErr == kAXErrorCannotComplete && outBusyErr != NULL) {
            *outBusyErr = srErr;
        }
        NSString *pSub = @"";
        if (srErr == kAXErrorSuccess && srVal != NULL) {
            if (CFGetTypeID(srVal) == CFStringGetTypeID()) {
                pSub = [(__bridge NSString *)srVal copy];
            }
            CFRelease(srVal);
        } else if (srVal != NULL) {
            CFRelease(srVal);
        }

        if ([pRole isEqualToString:@"AXSecureTextField"] ||
            [pSub isEqualToString:@"AXSecureTextField"]) {
            foundSecure = true;
            break;
        }
    }
    if (cur != NULL) {
        CFRelease(cur);
    }
    return foundSecure;
}

size_t gg_macos_query_context(GgMacContextRaw *out_raw, uint8_t *utf8_buf, size_t utf8_cap) {
    if (!out_raw) return 0;
    memset(out_raw, 0, sizeof(GgMacContextRaw));

    @autoreleasepool {
        NSArray<NSScreen *> *screens = [NSScreen screens];
        out_raw->display_count = (uint32_t)(screens.count > 0 ? screens.count : 1);
        out_raw->click_seq = g_ext_click_seq;
        out_raw->last_click_x = g_last_ext_click_x;
        out_raw->last_click_y = g_last_ext_click_y;
        out_raw->last_click_is_touch = g_last_ext_click_is_touch;
        out_raw->multiselect_active = g_finder_multiselect_enabled ? 1 : 0;
        out_raw->touch_select_armed = g_touch_select_armed ? 1 : 0;
        bool trusted = AXIsProcessTrusted();
        out_raw->ax_trusted = trusted ? 1 : 0;
        if (IsSecureEventInputEnabled()) {
            out_raw->is_secure_input = 1;
        }

        NSPasteboard *pb = [NSPasteboard generalPasteboard];
        if (pb != nil) {
            BOOL hasFile =
                [pb canReadItemWithDataConformingToTypes:@[ @"public.file-url", NSFilenamesPboardType ]];
            BOOL hasText = [pb canReadItemWithDataConformingToTypes:@[ NSPasteboardTypeString ]];
            out_raw->clipboard_has_files = hasFile ? 1 : 0;
            out_raw->clipboard_has_text = hasText ? 1 : 0;
        }

        NSRunningApplication *app = [[NSWorkspace sharedWorkspace] frontmostApplication];
        if (app == nil) {
            g_last_queried_secure_input = (out_raw->is_secure_input != 0);
            return 0;
        }
        pid_t pid = app.processIdentifier;
        out_raw->front_pid = (int32_t)pid;
        NSString *bundleId = app.bundleIdentifier.lowercaseString ?: @"";
        NSString *appName = app.localizedName ?: @"";
        bool isFinder = [bundleId isEqualToString:@"com.apple.finder"];
        out_raw->is_finder = isFinder ? 1 : 0;
        out_raw->is_terminal = gg_macos_frontmost_is_terminal() ? 1 : 0;

        if (!isFinder && g_finder_multiselect_enabled) {
            gg_macos_set_finder_multiselect(false);
            out_raw->multiselect_active = 0;
        }

        NSString *currentDir = @"";
        NSString *selectedText = @"";
        NSMutableArray<NSString *> *selectedPaths = [NSMutableArray array];
        bool foundFullscreen = false;

        if (trusted && pid > 0) {
            gg_apply_edge_taps_state();
            gg_rebind_ax_observer_for_frontmost();

            AXUIElementRef axApp = gg_create_ax_app_with_timeout(pid, GG_AX_QUERY_TIMEOUT_SEC);
            if (axApp != NULL) {
                // 1. 检查当前焦点窗口
                CFTypeRef winVal = NULL;
                AXUIElementRef axWin = NULL;
                CGRect winRect = CGRectZero;
                AXError winErr =
                    AXUIElementCopyAttributeValue(axApp, kAXFocusedWindowAttribute, &winVal);
                if (winErr == kAXErrorSuccess && winVal != NULL) {
                    axWin = (AXUIElementRef)winVal;
                    NSString *winRole = gg_ax_copy_string_attr(axWin, kAXRoleAttribute) ?: @"";
                    NSString *winSubrole =
                        gg_ax_copy_string_attr(axWin, kAXSubroleAttribute) ?: @"";
                    if ([winRole isEqualToString:@"AXWindow"] &&
                        ![winSubrole isEqualToString:@"AXDesktop"] &&
                        gg_ax_get_rect(axWin, &winRect) && winRect.size.width > 80.0 &&
                        winRect.size.height > 60.0) {
                        out_raw->has_window = 1;
                        NSString *wTitle = gg_ax_copy_string_attr(axWin, kAXTitleAttribute) ?: @"";
                        uint64_t h = 14695981039346656037ULL;
                        h ^= (uint64_t)(uint32_t)pid;
                        h *= 1099511628211ULL;
                        h = gg_fnv1a_hash_str(h, wTitle);
                        out_raw->window_hash = h;

                        if (screens.count > 0) {
                            NSUInteger sIdx = gg_screen_index_for_ax_rect(winRect);
                            CGRect vis = gg_screen_visible_ax_rect(screens[sIdx]);
                            if (gg_rect_is_nearly_equal(winRect, vis, 18.0)) {
                                out_raw->window_is_maximized = 1;
                            }
                            CGRect fullSr = gg_screen_full_ax_rect(screens[sIdx]);
                            if (gg_rect_is_nearly_equal(winRect, fullSr, 4.0)) {
                                foundFullscreen = true;
                            }
                        }
                        bool axFs = false;
                        if (gg_ax_copy_bool_attr(axWin, CFSTR("AXFullScreen"), &axFs) && axFs) {
                            foundFullscreen = true;
                        }
                        if (gg_evaluate_click_hits_window_chrome(pid, axWin, winRect)) {
                            out_raw->hit_window_chrome = 1;
                        }
                    } else if (isFinder) {
                        out_raw->is_desktop_surface = 1;
                    }
                } else if (isFinder) {
                    out_raw->is_desktop_surface = 1;
                }

                // 2. 检查聚焦 UI 元素（输入框聚焦、密码框探测、选中文本）
                CFTypeRef focVal = NULL;
                AXUIElementRef axFocused = NULL;
                AXError focErr =
                    AXUIElementCopyAttributeValue(axApp, kAXFocusedUIElementAttribute, &focVal);
                AXError focRoleErr = kAXErrorSuccess;
                AXError focSubroleErr = kAXErrorSuccess;
                AXError secureParentErr = kAXErrorSuccess;
                if (focErr == kAXErrorSuccess && focVal != NULL) {
                    axFocused = (AXUIElementRef)focVal;
                    CFTypeRef fRoleVal = NULL;
                    focRoleErr =
                        AXUIElementCopyAttributeValue(axFocused, kAXRoleAttribute, &fRoleVal);
                    NSString *fRole = @"";
                    if (focRoleErr == kAXErrorSuccess && fRoleVal != NULL) {
                        if (CFGetTypeID(fRoleVal) == CFStringGetTypeID()) {
                            fRole = [(__bridge NSString *)fRoleVal copy];
                        }
                        CFRelease(fRoleVal);
                    } else if (fRoleVal != NULL) {
                        CFRelease(fRoleVal);
                    }
                    CFTypeRef fSubVal = NULL;
                    focSubroleErr =
                        AXUIElementCopyAttributeValue(axFocused, kAXSubroleAttribute, &fSubVal);
                    NSString *fSub = @"";
                    if (focSubroleErr == kAXErrorSuccess && fSubVal != NULL) {
                        if (CFGetTypeID(fSubVal) == CFStringGetTypeID()) {
                            fSub = [(__bridge NSString *)fSubVal copy];
                        }
                        CFRelease(fSubVal);
                    } else if (fSubVal != NULL) {
                        CFRelease(fSubVal);
                    }

                    if (gg_ax_is_secure_text_field_hierarchy(axFocused, fRole, fSub,
                                                             &secureParentErr)) {
                        out_raw->is_secure_input = 1;
                        out_raw->is_editable_input = 1;
                    }
                    if (isFinder) {
                        bool hitDesktopAnc = [fSub isEqualToString:@"AXDesktop"];
                        if (!hitDesktopAnc) {
                            AXUIElementRef dCur = (AXUIElementRef)CFRetain(axFocused);
                            for (int up = 0; up < 4 && dCur != NULL; up++) {
                                NSString *dSub =
                                    gg_ax_copy_string_attr(dCur, kAXSubroleAttribute) ?: @"";
                                if ([dSub isEqualToString:@"AXDesktop"]) {
                                    hitDesktopAnc = true;
                                    break;
                                }
                                NSString *dRole =
                                    gg_ax_copy_string_attr(dCur, kAXRoleAttribute) ?: @"";
                                if ([dRole isEqualToString:@"AXWindow"]) {
                                    break;
                                }
                                CFTypeRef pVal = NULL;
                                if (AXUIElementCopyAttributeValue(dCur, kAXParentAttribute,
                                                                  &pVal) == kAXErrorSuccess &&
                                    pVal != NULL) {
                                    CFRelease(dCur);
                                    dCur = (AXUIElementRef)pVal;
                                } else {
                                    break;
                                }
                            }
                            if (dCur != NULL) {
                                CFRelease(dCur);
                            }
                        }
                        if (hitDesktopAnc) {
                            out_raw->is_desktop_surface = 1;
                            out_raw->has_window = 0;
                            out_raw->hit_window_chrome = 0;
                            out_raw->window_hash = 0;
                        } else if (out_raw->has_window == 0 &&
                                   ([fRole isEqualToString:@"AXScrollArea"] ||
                                    [fRole isEqualToString:@"AXGroup"] ||
                                    [fRole isEqualToString:@"AXList"])) {
                            out_raw->is_desktop_surface = 1;
                        }
                    }

                    bool editableAttr = false;
                    bool hasEditableAttr =
                        gg_ax_copy_bool_attr(axFocused, CFSTR("AXEditable"), &editableAttr);
                    if ([fRole isEqualToString:@"AXTextField"] ||
                        [fRole isEqualToString:@"AXSearchField"] ||
                        [fRole isEqualToString:@"AXComboBox"] ||
                        (hasEditableAttr && editableAttr)) {
                        out_raw->is_editable_input = 1;
                    } else if ([fRole isEqualToString:@"AXTextArea"]) {
                        // 部分只读视图也使用 AXTextArea，检查 kAXValueAttribute 是否可写或 AXEditable
                        Boolean settable = false;
                        if (hasEditableAttr) {
                            if (editableAttr) out_raw->is_editable_input = 1;
                        } else if (AXUIElementIsAttributeSettable(axFocused, kAXValueAttribute,
                                                                  &settable) == kAXErrorSuccess &&
                                   settable) {
                            out_raw->is_editable_input = 1;
                        }
                    }

                    // 隐私短路：一旦判定为密码框或系统级安全输入态，绝不向聚焦元素读取 kAXSelectedTextAttribute 或选区坐标
                    if (out_raw->is_secure_input == 0) {
                        NSString *foundSelTxt = nil;
                        bool gotAxSelBounds = false;
                        CGRect axStartRect = CGRectZero;
                        CGRect axEndRect = CGRectZero;
                        gg_ax_extract_selection_on_element(axFocused, &foundSelTxt, &gotAxSelBounds,
                                                           &axStartRect, &axEndRect);
                        if (foundSelTxt != nil && foundSelTxt.length > 0) {
                            out_raw->has_selected_text = 1;
                            selectedText = foundSelTxt;
                        }
                        if (gotAxSelBounds) {
                            out_raw->sel_bounds_valid = 1;
                            out_raw->sel_start_x = CGRectGetMinX(axStartRect);
                            out_raw->sel_start_y = CGRectGetMaxY(axStartRect);
                            out_raw->sel_start_mid_y = CGRectGetMidY(axStartRect);
                            out_raw->sel_end_x = CGRectGetMaxX(axEndRect);
                            out_raw->sel_end_y = CGRectGetMaxY(axEndRect);
                            out_raw->sel_end_mid_y = CGRectGetMidY(axEndRect);
                            g_sel_anchors_valid = true;
                            g_sel_anchors_pid = pid;
                            g_sel_anchor_start =
                                CGPointMake(out_raw->sel_start_x + 2.0, out_raw->sel_start_mid_y);
                            g_sel_anchor_end =
                                CGPointMake(fmax(out_raw->sel_end_x - 2.0, out_raw->sel_start_x),
                                            out_raw->sel_end_mid_y);
                        }
                    }
                }

                // 若刚刚通过「触屏划词」选中了终端/画布文字，或该应用未暴露 AXBoundsForRange，则回退使用划词起止坐标
                if (out_raw->is_secure_input == 0 && g_touch_select_has_active_range &&
                    g_sel_anchors_valid && g_sel_anchors_pid == pid) {
                    out_raw->has_selected_text = 1;
                }
                if (out_raw->is_secure_input == 0 && out_raw->has_selected_text &&
                    !out_raw->sel_bounds_valid && g_sel_anchors_valid && g_sel_anchors_pid == pid) {
                    double dx = g_sel_anchor_end.x - g_sel_anchor_start.x;
                    double dy = g_sel_anchor_end.y - g_sel_anchor_start.y;
                    if ((dx * dx + dy * dy) >= 16.0 || g_touch_select_has_active_range) {
                        CGPoint p0 = g_sel_anchor_start;
                        CGPoint p1 = g_sel_anchor_end;
                        bool swapPts = (p1.y < p0.y - 10.0) ||
                                       (fabs(p1.y - p0.y) <= 10.0 && p1.x < p0.x);
                        if (swapPts) {
                            CGPoint tmp = p0;
                            p0 = p1;
                            p1 = tmp;
                        }
                        out_raw->sel_bounds_valid = 1;
                        out_raw->sel_start_x = p0.x;
                        out_raw->sel_start_y = p0.y + 11.0;
                        out_raw->sel_start_mid_y = p0.y;
                        out_raw->sel_end_x = p1.x;
                        out_raw->sel_end_y = p1.y + 11.0;
                        out_raw->sel_end_mid_y = p1.y;
                    }
                }

                // 3. Finder 文件与当前目录提取（覆盖图标/列表/分栏/画廊 + 桌面，自动排除左栏边栏）
                if (isFinder) {
                    if (out_raw->has_window && axWin != NULL) {
                        currentDir = gg_ax_finder_window_dir(axWin) ?: @"";
                    } else if (out_raw->is_desktop_surface) {
                        currentDir =
                            [NSHomeDirectory() stringByAppendingPathComponent:@"Desktop"] ?: @"";
                    }

                    NSMutableSet<NSString *> *seen = [NSMutableSet set];
                    uint32_t totalSel = 0;
                    bool gotSel = false;
                    if (axFocused != NULL && out_raw->is_editable_input == 0 &&
                        !gg_ax_is_finder_sidebar(axFocused)) {
                        // 自聚焦控件向上回溯至所属列表/大纲/分栏容器，精准锁定当前焦点面板选区
                        AXUIElementRef curAnc = (AXUIElementRef)CFRetain(axFocused);
                        for (int up = 0; up < 4 && curAnc != NULL && !gotSel; up++) {
                            if (gg_ax_is_finder_sidebar(curAnc)) {
                                break;
                            }
                            NSString *aRole =
                                gg_ax_copy_string_attr(curAnc, kAXRoleAttribute) ?: @"";
                            if ([aRole isEqualToString:@"AXWindow"] ||
                                [aRole isEqualToString:@"AXSplitGroup"]) {
                                break;
                            }
                            if ([aRole isEqualToString:@"AXBrowser"]) {
                                gotSel = gg_ax_walk_finder_selection(
                                    curAnc, 4, currentDir, selectedPaths, seen, &totalSel);
                                break;
                            }
                            gotSel = gg_ax_extract_selected_from_container(
                                curAnc, currentDir, selectedPaths, seen, &totalSel);
                            if (!gotSel) {
                                CFTypeRef pVal = NULL;
                                if (AXUIElementCopyAttributeValue(curAnc, kAXParentAttribute,
                                                                  &pVal) == kAXErrorSuccess &&
                                    pVal != NULL) {
                                    CFRelease(curAnc);
                                    curAnc = (AXUIElementRef)pVal;
                                } else {
                                    break;
                                }
                            }
                        }
                        if (curAnc != NULL) {
                            CFRelease(curAnc);
                        }
                        if (!gotSel) {
                            gotSel = gg_ax_walk_finder_selection(
                                axFocused, 4, currentDir, selectedPaths, seen, &totalSel);
                        }
                    }
                    if (!gotSel && axWin != NULL && out_raw->is_desktop_surface == 0) {
                        gotSel = gg_ax_walk_finder_selection(axWin, 10, currentDir, selectedPaths,
                                                             seen, &totalSel);
                    }
                    out_raw->selected_file_count =
                        gotSel ? (totalSel > 0 ? totalSel : (uint32_t)selectedPaths.count) : 0;

                    if (currentDir.length == 0 && selectedPaths.count > 0) {
                        currentDir =
                            [selectedPaths.firstObject stringByDeletingLastPathComponent] ?: @"";
                    }
                }

                if ((winErr == kAXErrorCannotComplete || focErr == kAXErrorCannotComplete ||
                     focRoleErr == kAXErrorCannotComplete ||
                     focSubroleErr == kAXErrorCannotComplete ||
                     secureParentErr == kAXErrorCannotComplete) &&
                    !app.terminated) {
                    out_raw->ax_busy_timeout = 1;
                }

                if (axFocused != NULL) CFRelease(axFocused);
                if (axWin != NULL) CFRelease(axWin);
                CFRelease(axApp);
            }
        }
        g_front_window_is_fullscreen = foundFullscreen;
        g_last_queried_secure_input = (out_raw->is_secure_input != 0);

        // 组装 NUL 分隔的 UTF-8 缓冲区:
        // [0] bundleId \0 [1] appName \0 [2] currentDir \0 [3] selectedText \0 [4..] selectedPaths...
        NSMutableData *payload = [NSMutableData dataWithCapacity:512];
        NSArray<NSString *> *headFields = @[
            gg_sanitize_no_nul(bundleId),
            gg_sanitize_no_nul(appName),
            gg_sanitize_no_nul(currentDir),
            gg_sanitize_no_nul(selectedText),
        ];
        uint8_t nul = 0;
        for (NSString *f in headFields) {
            NSData *d = [f dataUsingEncoding:NSUTF8StringEncoding];
            if (d.length > 0) [payload appendData:d];
            [payload appendBytes:&nul length:1];
        }
        for (NSString *p in selectedPaths) {
            NSString *clean = gg_sanitize_no_nul(p);
            NSData *d = [clean dataUsingEncoding:NSUTF8StringEncoding];
            if (d.length > 0) {
                [payload appendData:d];
                [payload appendBytes:&nul length:1];
            }
        }

        size_t len = payload.length;
        if (utf8_buf != NULL && utf8_cap > 0) {
            size_t toCopy = len < utf8_cap ? len : utf8_cap;
            memcpy(utf8_buf, payload.bytes, toCopy);
            return toCopy;
        }
        return len;
    }
}

bool gg_macos_window_action(uint32_t action) {
    @autoreleasepool {
        if (action == GG_WIN_ACT_CLOSE) {
            return gg_macos_close_frontmost_window();
        }
        if (!AXIsProcessTrusted()) return false;

        NSRunningApplication *app = [[NSWorkspace sharedWorkspace] frontmostApplication];
        if (app == nil) return false;
        pid_t pid = app.processIdentifier;
        if (pid <= 0) return false;

        AXUIElementRef axApp = gg_create_ax_app_with_timeout(pid, GG_AX_ACTION_TIMEOUT_SEC);
        if (axApp == NULL) return false;
        CFTypeRef winVal = NULL;
        AXError err = AXUIElementCopyAttributeValue(axApp, kAXFocusedWindowAttribute, &winVal);
        CFRelease(axApp);
        if (err != kAXErrorSuccess || winVal == NULL) {
            return false;
        }
        AXUIElementRef axWin = (AXUIElementRef)winVal;
        AXUIElementSetMessagingTimeout(axWin, GG_AX_ACTION_TIMEOUT_SEC);

        if (action == GG_WIN_ACT_MINIMIZE) {
            AXError e = AXUIElementSetAttributeValue(axWin, kAXMinimizedAttribute, kCFBooleanTrue);
            CFRelease(axWin);
            gg_schedule_context_notify(80);
            return e == kAXErrorSuccess;
        }
        if (action == GG_WIN_ACT_FULLSCREEN) {
            bool curFs = false;
            gg_ax_copy_bool_attr(axWin, CFSTR("AXFullScreen"), &curFs);
            AXError e = AXUIElementSetAttributeValue(
                axWin, CFSTR("AXFullScreen"), curFs ? kCFBooleanFalse : kCFBooleanTrue);
            CFRelease(axWin);
            gg_schedule_context_notify(180);
            return e == kAXErrorSuccess;
        }

        CGRect curRect = CGRectZero;
        if (!gg_ax_get_rect(axWin, &curRect)) {
            CFRelease(axWin);
            return false;
        }
        NSArray<NSScreen *> *screens = [NSScreen screens];
        if (screens.count == 0) {
            CFRelease(axWin);
            return false;
        }
        NSUInteger sIdx = gg_screen_index_for_ax_rect(curRect);
        CGRect vis = gg_screen_visible_ax_rect(screens[sIdx]);
        NSString *saveKey = gg_window_frame_key(pid, axWin);

        CGRect target = curRect;
        switch (action) {
            case GG_WIN_ACT_LEFT_HALF: {
                CGFloat hw = floor(vis.size.width * 0.5);
                target = CGRectMake(vis.origin.x, vis.origin.y, hw, vis.size.height);
                break;
            }
            case GG_WIN_ACT_RIGHT_HALF: {
                CGFloat hw = floor(vis.size.width * 0.5);
                target = CGRectMake(vis.origin.x + hw, vis.origin.y, vis.size.width - hw,
                                    vis.size.height);
                break;
            }
            case GG_WIN_ACT_TOP_HALF: {
                CGFloat hh = floor(vis.size.height * 0.5);
                target = CGRectMake(vis.origin.x, vis.origin.y, vis.size.width, hh);
                break;
            }
            case GG_WIN_ACT_BOTTOM_HALF: {
                CGFloat hh = floor(vis.size.height * 0.5);
                target = CGRectMake(vis.origin.x, vis.origin.y + hh, vis.size.width,
                                    vis.size.height - hh);
                break;
            }
            case GG_WIN_ACT_MAXIMIZE_RESTORE: {
                if (gg_rect_is_nearly_equal(curRect, vis, 18.0)) {
                    NSValue *saved = g_saved_window_frames[saveKey];
                    if (saved != nil) {
                        NSRect nr = saved.rectValue;
                        target = CGRectMake(nr.origin.x, nr.origin.y, nr.size.width, nr.size.height);
                        [g_saved_window_frames removeObjectForKey:saveKey];
                    } else {
                        CGFloat nw = round(vis.size.width * 0.76);
                        CGFloat nh = round(vis.size.height * 0.78);
                        target = CGRectMake(vis.origin.x + round((vis.size.width - nw) * 0.5),
                                            vis.origin.y + round((vis.size.height - nh) * 0.5), nw,
                                            nh);
                    }
                } else {
                    if (g_saved_window_frames != nil) {
                        NSRect nr = NSMakeRect(curRect.origin.x, curRect.origin.y,
                                               curRect.size.width, curRect.size.height);
                        g_saved_window_frames[saveKey] = [NSValue valueWithRect:nr];
                    }
                    target = vis;
                }
                break;
            }
            case GG_WIN_ACT_CENTER: {
                CGFloat cw = curRect.size.width;
                CGFloat ch = curRect.size.height;
                if (gg_rect_is_nearly_equal(curRect, vis, 18.0) || cw > vis.size.width * 0.96) {
                    cw = round(vis.size.width * 0.76);
                    ch = round(vis.size.height * 0.80);
                }
                cw = fmin(cw, vis.size.width);
                ch = fmin(ch, vis.size.height);
                target = CGRectMake(vis.origin.x + round((vis.size.width - cw) * 0.5),
                                    vis.origin.y + round((vis.size.height - ch) * 0.5), cw, ch);
                break;
            }
            case GG_WIN_ACT_NEXT_DISPLAY: {
                if (screens.count > 1) {
                    NSUInteger nextIdx = (sIdx + 1) % screens.count;
                    CGRect nextVis = gg_screen_visible_ax_rect(screens[nextIdx]);
                    CGFloat rx = (curRect.origin.x - vis.origin.x) / fmax(vis.size.width, 1.0);
                    CGFloat ry = (curRect.origin.y - vis.origin.y) / fmax(vis.size.height, 1.0);
                    CGFloat rw = curRect.size.width / fmax(vis.size.width, 1.0);
                    CGFloat rh = curRect.size.height / fmax(vis.size.height, 1.0);
                    target = CGRectMake(round(nextVis.origin.x + rx * nextVis.size.width),
                                        round(nextVis.origin.y + ry * nextVis.size.height),
                                        round(fmin(rw * nextVis.size.width, nextVis.size.width)),
                                        round(fmin(rh * nextVis.size.height, nextVis.size.height)));
                }
                break;
            }
            default:
                break;
        }

        gg_ax_set_rect(axWin, target);
        CFRelease(axWin);
        gg_schedule_context_notify(60);
        return true;
    }
}

size_t gg_macos_clipboard_get_utf8(uint8_t *utf8_buf, size_t utf8_cap) {
    @autoreleasepool {
        NSPasteboard *pb = [NSPasteboard generalPasteboard];
        if (pb == nil) return 0;
        NSString *str = [pb stringForType:NSPasteboardTypeString];
        if (str == nil || str.length == 0) return 0;
        NSData *data = [str dataUsingEncoding:NSUTF8StringEncoding];
        if (data == nil || data.length == 0) return 0;
        size_t len = data.length;
        if (utf8_buf != NULL && utf8_cap > 0) {
            size_t toCopy = len < utf8_cap ? len : utf8_cap;
            memcpy(utf8_buf, data.bytes, toCopy);
            return toCopy;
        }
        return len;
    }
}

void gg_macos_post_wakeup(void) {
    dispatch_async(dispatch_get_main_queue(), ^{
        gg_post_wakeup_event();
    });
}

void gg_macos_set_tray_update_label(const uint8_t *utf8_ptr, size_t utf8_len) {
    @autoreleasepool {
        if (utf8_ptr == NULL || utf8_len == 0) return;
        NSString *label = [[NSString alloc] initWithBytes:utf8_ptr
                                                   length:utf8_len
                                                 encoding:NSUTF8StringEncoding];
        if (label == nil || label.length == 0) return;
        dispatch_async(dispatch_get_main_queue(), ^{
            if (g_update_menu_item != nil && ![g_update_menu_item.title isEqualToString:label]) {
                g_update_menu_item.title = label;
            }
        });
    }
}

void gg_macos_set_tray_ball_hidden(bool hidden) {
    dispatch_async(dispatch_get_main_queue(), ^{
        if (g_hide_ball_menu_item != nil) {
            g_hide_ball_menu_item.state =
                hidden ? NSControlStateValueOn : NSControlStateValueOff;
        }
    });
}

void gg_macos_set_tray_autostart_enabled(bool enabled) {
    dispatch_async(dispatch_get_main_queue(), ^{
        if (g_autostart_menu_item != nil) {
            g_autostart_menu_item.state =
                enabled ? NSControlStateValueOn : NSControlStateValueOff;
        }
    });
}

static bool gg_is_running_in_app_bundle(void) {
    NSBundle *bundle = [NSBundle mainBundle];
    if (bundle == nil) return false;
    NSString *bundlePath = bundle.bundlePath;
    if (bundlePath == nil || ![bundlePath.pathExtension.lowercaseString isEqualToString:@"app"]) {
        return false;
    }
    NSString *bundleId = bundle.bundleIdentifier;
    return (bundleId != nil && bundleId.length > 0);
}

int32_t gg_macos_smapp_autostart_status(void) {
    @autoreleasepool {
        if (!gg_is_running_in_app_bundle()) {
            return 3;
        }
        if (@available(macOS 13.0, *)) {
            SMAppService *service = [SMAppService mainAppService];
            if (service == nil) {
                return 3;
            }
            switch (service.status) {
                case SMAppServiceStatusEnabled:
                    return 1;
                case SMAppServiceStatusRequiresApproval:
                    return 2;
                case SMAppServiceStatusNotRegistered:
                case SMAppServiceStatusNotFound:
                default:
                    return 0;
            }
        }
        return 3;
    }
}

int32_t gg_macos_smapp_set_autostart(bool enabled) {
    @autoreleasepool {
        if (!gg_is_running_in_app_bundle()) {
            return -1;
        }
        if (@available(macOS 13.0, *)) {
            SMAppService *service = [SMAppService mainAppService];
            if (service == nil) {
                return -1;
            }
            if (enabled) {
                if (service.status == SMAppServiceStatusEnabled) {
                    return 1;
                }
                NSError *err = nil;
                BOOL ok = [service registerAndReturnError:&err];
                SMAppServiceStatus st = service.status;
                if (ok && st == SMAppServiceStatusEnabled) {
                    return 1;
                }
                if (st == SMAppServiceStatusRequiresApproval) {
                    [SMAppService openSystemSettingsLoginItems];
                    return 2;
                }
                return -1;
            } else {
                SMAppServiceStatus st = service.status;
                if (st == SMAppServiceStatusNotRegistered || st == SMAppServiceStatusNotFound) {
                    return 0;
                }
                NSError *err = nil;
                BOOL ok = [service unregisterAndReturnError:&err];
                SMAppServiceStatus after = service.status;
                if (ok || after == SMAppServiceStatusNotRegistered ||
                    after == SMAppServiceStatusNotFound) {
                    return 0;
                }
                return -1;
            }
        }
        return -1;
    }
}

static bool gg_send_core_dock_expose_notification(CFStringRef name) {
    typedef void (*CoreDockSendNotificationFn)(CFStringRef, void *);
    static CoreDockSendNotificationFn s_send = NULL;
    static dispatch_once_t onceToken;
    dispatch_once(&onceToken, ^{
        s_send = (CoreDockSendNotificationFn)dlsym(RTLD_DEFAULT, "CoreDockSendNotification");
    });
    if (s_send != NULL) {
        s_send(name, NULL);
        return true;
    }
    return false;
}

void gg_macos_open_mission_control(void) {
    @autoreleasepool {
        if (gg_send_core_dock_expose_notification(CFSTR("com.apple.expose.awake"))) {
            return;
        }
        NSURL *mcURL = [NSURL fileURLWithPath:@"/System/Applications/Mission Control.app"];
        [[NSWorkspace sharedWorkspace] openApplicationAtURL:mcURL
                                              configuration:[NSWorkspaceOpenConfiguration configuration]
                                          completionHandler:nil];
    }
}

void gg_macos_open_app_expose(void) {
    @autoreleasepool {
        if (gg_send_core_dock_expose_notification(CFSTR("com.apple.expose.front.awake"))) {
            return;
        }
        gg_macos_open_mission_control();
    }
}

void gg_macos_show_desktop(void) {
    @autoreleasepool {
        gg_send_core_dock_expose_notification(CFSTR("com.apple.showdesktop.awake"));
    }
}

void gg_macos_toggle_launchpad(void) {
    @autoreleasepool {
        if (gg_send_core_dock_expose_notification(CFSTR("com.apple.launchpad.toggle"))) {
            return;
        }
        NSURL *lpURL = [NSURL fileURLWithPath:@"/System/Applications/Launchpad.app"];
        [[NSWorkspace sharedWorkspace] openApplicationAtURL:lpURL
                                              configuration:[NSWorkspaceOpenConfiguration configuration]
                                          completionHandler:nil];
    }
}

// ====================== 手机式屏幕边缘手势（双阶段低功耗 CGEventTap + 延迟点击回放） ======================

#define GG_MAX_CACHED_SCREENS 12

typedef struct {
    CGRect rect;
    bool is_primary;
} GgCachedEdgeScreen;

enum {
    GG_EDGE_CAND_NONE = 0,
    GG_EDGE_CAND_BOTTOM = 1,
};

enum {
    GG_EDGE_PHASE_IDLE = 0,
    GG_EDGE_PHASE_CANDIDATE = 1,
    GG_EDGE_PHASE_ACTIVE = 2,
    GG_EDGE_PHASE_FS_WAKE = 3,
};

static GgCachedEdgeScreen g_edge_screens[GG_MAX_CACHED_SCREENS];
static size_t g_edge_screen_count = 0;

static bool g_edge_cfg_enabled = false;
static bool g_edge_cfg_bottom = true;
static bool g_edge_cfg_touch_only = false;
static bool g_edge_cfg_fs_double = false;
static uint32_t g_edge_cfg_display_scope = 0; // 0: all, 1: external, 2: primary

static CFMachPortRef g_edge_down_tap = NULL;
static CFRunLoopSourceRef g_edge_down_tap_source = NULL;
static CFMachPortRef g_edge_track_tap = NULL;
static CFRunLoopSourceRef g_edge_track_tap_source = NULL;

static int g_edge_phase = GG_EDGE_PHASE_IDLE;
static int g_edge_cand_kind = GG_EDGE_CAND_NONE;
static uint32_t g_edge_active_role = 0;
static CGPoint g_edge_start_pt = {0.0, 0.0};
static CGPoint g_edge_cur_pt = {0.0, 0.0};
static CGEventFlags g_edge_start_flags = 0;
static uint8_t g_edge_is_touch = 0;
static CGRect g_edge_active_screen = {{0.0, 0.0}, {1440.0, 900.0}};
static uint64_t g_edge_session_token = 0;
static uint64_t g_edge_hold_token = 0;
static CGPoint g_edge_hold_anchor_pt = {0.0, 0.0};
static bool g_edge_hold_armed = false;
static bool g_edge_hold_fired = false;
static CFAbsoluteTime g_edge_last_fs_wake_at = 0.0;

static void gg_refresh_cached_edge_screens(void) {
    @autoreleasepool {
        NSArray<NSScreen *> *screens = [NSScreen screens];
        size_t n = 0;
        for (NSUInteger i = 0; i < screens.count && n < GG_MAX_CACHED_SCREENS; i++) {
            CGRect r = gg_screen_full_ax_rect(screens[i]);
            if (r.size.width >= 200.0 && r.size.height >= 200.0) {
                g_edge_screens[n].rect = r;
                g_edge_screens[n].is_primary = (i == 0);
                n++;
            }
        }
        g_edge_screen_count = n;
    }
}

static bool gg_point_in_any_other_cached_screen(CGPoint probe, size_t selfIdx) {
    for (size_t j = 0; j < g_edge_screen_count; j++) {
        if (j == selfIdx) continue;
        if (CGRectContainsPoint(g_edge_screens[j].rect, probe)) {
            return true;
        }
    }
    return false;
}

static bool gg_screen_matches_edge_scope(size_t idx) {
    if (g_edge_cfg_display_scope == 2) {
        return g_edge_screens[idx].is_primary;
    }
    if (g_edge_cfg_display_scope == 1) {
        if (g_edge_screen_count <= 1) {
            return true;
        }
        return !g_edge_screens[idx].is_primary;
    }
    return true;
}

static int gg_hit_test_edge_zone(CGPoint pt, CGRect *outScreenRect) {
    for (size_t i = 0; i < g_edge_screen_count; i++) {
        if (!gg_screen_matches_edge_scope(i)) continue;
        CGRect sr = g_edge_screens[i].rect;
        if (!CGRectContainsPoint(CGRectInset(sr, -2.0, -2.0), pt)) {
            continue;
        }

        // 屏幕底边居中手势带（覆盖触屏从最底边 0..34pt 直接上划，避开四角 64pt 窗口缩放区与双屏接缝）
        if (g_edge_cfg_bottom) {
            double bot_y = CGRectGetMaxY(sr);
            if (pt.y >= bot_y - 34.0 && pt.y <= bot_y + 2.0) {
                double mid_x = CGRectGetMidX(sr);
                double half_w = fmin(fmax(sr.size.width * 0.24, 130.0), 300.0);
                double corner_guard = 64.0;
                double min_x = fmax(CGRectGetMinX(sr) + corner_guard, mid_x - half_w);
                double max_x = fmin(CGRectGetMaxX(sr) - corner_guard, mid_x + half_w);
                if (pt.x >= min_x && pt.x <= max_x &&
                    !gg_point_in_any_other_cached_screen(CGPointMake(pt.x, bot_y + 8.0), i)) {
                    if (outScreenRect) *outScreenRect = sr;
                    return GG_EDGE_CAND_BOTTOM;
                }
            }
        }
    }
    return GG_EDGE_CAND_NONE;
}

static void gg_edge_set_track_tap_enabled(bool enabled) {
    if (g_edge_track_tap != NULL) {
        CGEventTapEnable(g_edge_track_tap, enabled);
    }
}

static void gg_edge_reset_state(void) {
    g_edge_phase = GG_EDGE_PHASE_IDLE;
    g_edge_cand_kind = GG_EDGE_CAND_NONE;
    g_edge_active_role = 0;
    g_edge_hold_armed = false;
    g_edge_hold_fired = false;
    g_edge_session_token++;
    g_edge_hold_token++;
    gg_edge_set_track_tap_enabled(false);
}

static void gg_edge_push_event(uint32_t kind, uint32_t role, CGPoint curPt, bool wakeup) {
    GgMacRawEvent ev = {0};
    ev.kind = kind;
    ev.role = role;
    ev.global_x = curPt.x;
    ev.global_y = curPt.y;
    ev.local_x = g_edge_active_screen.origin.x;
    ev.local_y = g_edge_active_screen.origin.y;
    ev.delta_x = curPt.x - g_edge_start_pt.x;
    ev.delta_y = curPt.y - g_edge_start_pt.y;
    ev.width = (uint32_t)llround(fmax(g_edge_active_screen.size.width, 320.0));
    ev.height = (uint32_t)llround(fmax(g_edge_active_screen.size.height, 240.0));
    ev.flags = (g_edge_is_touch & 1) | (g_edge_hold_fired ? 2 : 0);
    gg_rust_push_macos_event(ev);
    if (wakeup) {
        gg_post_wakeup_event();
    }
}

static void gg_edge_replay_down_and_optional_second(CGPoint downPt, bool sendSecond,
                                                    CGEventType secondType, CGPoint secondPt,
                                                    CGEventFlags flags) {
    CGEventRef dEv = CGEventCreateMouseEvent(gg_get_event_source(), kCGEventLeftMouseDown, downPt,
                                             kCGMouseButtonLeft);
    if (dEv != NULL) {
        CGEventSetIntegerValueField(dEv, kCGEventSourceUserData, GG_PASS_USER_DATA);
        CGEventSetIntegerValueField(dEv, kCGMouseEventClickState, 1);
        CGEventSetFlags(dEv, flags);
        CGEventPost(kCGHIDEventTap, dEv);
        CFRelease(dEv);
    }
    if (sendSecond) {
        CGEventRef sEv =
            CGEventCreateMouseEvent(gg_get_event_source(), secondType, secondPt, kCGMouseButtonLeft);
        if (sEv != NULL) {
            CGEventSetIntegerValueField(sEv, kCGEventSourceUserData, GG_PASS_USER_DATA);
            CGEventSetIntegerValueField(sEv, kCGMouseEventClickState, 1);
            CGEventSetFlags(sEv, flags);
            CGEventPost(kCGHIDEventTap, sEv);
            CFRelease(sEv);
        }
    }
}

static void gg_edge_arm_bottom_hold_timer_if_needed(CGPoint pt) {
    double dy = pt.y - g_edge_start_pt.y;
    if (g_edge_hold_fired) return;
    if (dy > -48.0) {
        if (g_edge_hold_armed) {
            g_edge_hold_armed = false;
            g_edge_hold_token++;
        }
        return;
    }
    double adx = pt.x - g_edge_hold_anchor_pt.x;
    double ady = pt.y - g_edge_hold_anchor_pt.y;
    if (g_edge_hold_armed && (adx * adx + ady * ady) <= 81.0) {
        return;
    }
    g_edge_hold_anchor_pt = pt;
    g_edge_hold_armed = true;
    uint64_t htok = ++g_edge_hold_token;
    uint64_t stok = g_edge_session_token;
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(235 * NSEC_PER_MSEC)),
                   dispatch_get_main_queue(), ^{
                       if (g_edge_phase == GG_EDGE_PHASE_ACTIVE &&
                           g_edge_active_role == GG_EDGE_ROLE_BOTTOM_UP &&
                           !g_edge_hold_fired && g_edge_session_token == stok &&
                           g_edge_hold_token == htok &&
                           (g_edge_cur_pt.y - g_edge_start_pt.y) <= -48.0) {
                           g_edge_hold_fired = true;
                           gg_edge_push_event(GG_EV_EDGE_GESTURE_HOLD, GG_EDGE_ROLE_BOTTOM_UP,
                                              g_edge_cur_pt, true);
                       }
                   });
}

// ---------- 底部小白条浮窗直连拖拽状态机（免 CGEventTap 竞争、零触发自动隐藏 Dock、零抢窗口底边缩放） ----------

static CFAbsoluteTime g_bar_direct_down_at = 0.0;
static double g_bar_direct_max_dist = 0.0;

static CGRect gg_find_screen_for_point(CGPoint pt) {
    if (g_edge_screen_count == 0) {
        gg_refresh_cached_edge_screens();
    }
    for (size_t i = 0; i < g_edge_screen_count; i++) {
        if (CGRectContainsPoint(CGRectInset(g_edge_screens[i].rect, -8.0, -8.0), pt)) {
            return g_edge_screens[i].rect;
        }
    }
    if (g_edge_screen_count > 0) {
        return g_edge_screens[0].rect;
    }
    return CGRectMake(0.0, 0.0, 1440.0, 900.0);
}

static void gg_homebar_direct_mouse_down(NSWindow *win, double gx, double gy, uint8_t isTouch,
                                         CGEventFlags flags) {
    if (g_edge_cfg_touch_only && !isTouch) {
        // 仅触屏模式下对物理鼠标直接穿透点击
        if (win != nil) {
            [win setIgnoresMouseEvents:YES];
            gg_edge_replay_down_and_optional_second(CGPointMake(gx, gy), false, kCGEventNull,
                                                    CGPointZero, flags);
            dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(220 * NSEC_PER_MSEC)),
                           dispatch_get_main_queue(), ^{
                               [win setIgnoresMouseEvents:NO];
                           });
        }
        return;
    }
    gg_edge_reset_state();
    CGPoint pt = CGPointMake(gx, gy);
    g_bar_direct_down = true;
    g_bar_direct_down_at = CFAbsoluteTimeGetCurrent();
    g_bar_direct_max_dist = 0.0;
    g_edge_phase = GG_EDGE_PHASE_CANDIDATE;
    g_edge_cand_kind = GG_EDGE_CAND_BOTTOM;
    g_edge_active_role = 0;
    g_edge_start_pt = pt;
    g_edge_cur_pt = pt;
    g_edge_start_flags = flags;
    g_edge_is_touch = isTouch;
    g_edge_active_screen = gg_find_screen_for_point(pt);
    g_edge_hold_armed = false;
    g_edge_hold_fired = false;
    g_edge_session_token++;
}

static void gg_homebar_direct_mouse_dragged(double gx, double gy) {
    if (!g_bar_direct_down) return;
    CGPoint pt = CGPointMake(gx, gy);
    g_edge_cur_pt = pt;
    double dx = pt.x - g_edge_start_pt.x;
    double dy = pt.y - g_edge_start_pt.y;
    double dist = sqrt(dx * dx + dy * dy);
    if (dist > g_bar_direct_max_dist) {
        g_bar_direct_max_dist = dist;
    }

    if (g_edge_phase == GG_EDGE_PHASE_CANDIDATE) {
        uint32_t committedRole = 0;
        if (dy <= -7.0 && fabs(dy) >= fabs(dx) * 0.72) {
            committedRole = GG_EDGE_ROLE_BOTTOM_UP;
        } else if (fabs(dx) >= 12.0 && fabs(dx) > fabs(dy) * 1.25) {
            committedRole = GG_EDGE_ROLE_BOTTOM_HORIZ;
        }
        if (committedRole != 0) {
            if (committedRole == GG_EDGE_ROLE_BOTTOM_UP && g_edge_cfg_fs_double &&
                g_front_window_is_fullscreen) {
                CFAbsoluteTime nowTs = CFAbsoluteTimeGetCurrent();
                if ((nowTs - g_edge_last_fs_wake_at) > 2.2) {
                    g_edge_last_fs_wake_at = nowTs;
                    g_edge_phase = GG_EDGE_PHASE_FS_WAKE;
                    g_edge_active_role = GG_EDGE_ROLE_FS_WAKE_HINT;
                    gg_edge_push_event(GG_EV_EDGE_GESTURE_BEGIN, GG_EDGE_ROLE_FS_WAKE_HINT, pt,
                                       true);
                    return;
                }
            }
            g_edge_phase = GG_EDGE_PHASE_ACTIVE;
            g_edge_active_role = committedRole;
            g_edge_hold_armed = false;
            g_edge_hold_fired = false;
            gg_edge_push_event(GG_EV_EDGE_GESTURE_BEGIN, committedRole, pt, false);
            gg_edge_push_event(GG_EV_EDGE_GESTURE_UPDATE, committedRole, pt, true);
            if (committedRole == GG_EDGE_ROLE_BOTTOM_UP) {
                gg_edge_arm_bottom_hold_timer_if_needed(pt);
            }
        }
        return;
    }

    if (g_edge_phase == GG_EDGE_PHASE_ACTIVE) {
        if (g_edge_active_role == GG_EDGE_ROLE_BOTTOM_UP) {
            gg_edge_arm_bottom_hold_timer_if_needed(pt);
        }
        gg_edge_push_event(GG_EV_EDGE_GESTURE_UPDATE, g_edge_active_role, pt, true);
    }
}

static void gg_homebar_direct_mouse_up(NSWindow *win, double gx, double gy) {
    if (!g_bar_direct_down) return;
    g_bar_direct_down = false;
    CGPoint pt = CGPointMake(gx, gy);
    g_edge_cur_pt = pt;

    if (g_edge_phase == GG_EDGE_PHASE_CANDIDATE) {
        // 原地轻点小白条未拖动：临时设为点击穿透并把这一下点击无损回放给底层按钮或 Dock
        CFAbsoluteTime dt = CFAbsoluteTimeGetCurrent() - g_bar_direct_down_at;
        CGPoint downPt = g_edge_start_pt;
        CGEventFlags fl = g_edge_start_flags;
        double maxDist = g_bar_direct_max_dist;
        gg_edge_reset_state();
        if (maxDist < 8.0 && dt < 0.30 && win != nil && AXIsProcessTrusted()) {
            [win setIgnoresMouseEvents:YES];
            gg_edge_replay_down_and_optional_second(downPt, true, kCGEventLeftMouseUp, pt, fl);
            dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(38 * NSEC_PER_MSEC)),
                           dispatch_get_main_queue(), ^{
                               [win setIgnoresMouseEvents:NO];
                           });
        }
        return;
    }

    if (g_edge_phase == GG_EDGE_PHASE_FS_WAKE) {
        gg_edge_reset_state();
        gg_edge_push_event(GG_EV_EDGE_GESTURE_END, GG_EDGE_ROLE_FS_WAKE_HINT, pt, true);
        return;
    }

    if (g_edge_phase == GG_EDGE_PHASE_ACTIVE) {
        uint32_t role = g_edge_active_role;
        bool holdFired = g_edge_hold_fired;
        uint8_t isTouch = g_edge_is_touch;
        CGPoint startPt = g_edge_start_pt;
        CGRect actScr = g_edge_active_screen;
        gg_edge_reset_state();

        GgMacRawEvent ev = {0};
        ev.kind = GG_EV_EDGE_GESTURE_END;
        ev.role = role;
        ev.global_x = pt.x;
        ev.global_y = pt.y;
        ev.local_x = actScr.origin.x;
        ev.local_y = actScr.origin.y;
        ev.delta_x = pt.x - startPt.x;
        ev.delta_y = pt.y - startPt.y;
        ev.width = (uint32_t)llround(fmax(actScr.size.width, 320.0));
        ev.height = (uint32_t)llround(fmax(actScr.size.height, 240.0));
        ev.flags = (isTouch & 1) | (holdFired ? 2 : 0);
        gg_rust_push_macos_event(ev);
        gg_post_wakeup_event();
        return;
    }
    gg_edge_reset_state();
}

static CGEventRef gg_edge_track_tap_cb(CGEventTapProxy proxy, CGEventType type, CGEventRef event,
                                       void *refcon) {
    (void)proxy;
    (void)refcon;
    if (type == kCGEventTapDisabledByTimeout || type == kCGEventTapDisabledByUserInput) {
        if (g_edge_phase != GG_EDGE_PHASE_IDLE && g_edge_track_tap != NULL) {
            CGEventTapEnable(g_edge_track_tap, true);
        }
        return event;
    }
    if (event == NULL) return event;
    if (CGEventGetIntegerValueField(event, kCGEventSourceUserData) == GG_PASS_USER_DATA) {
        return event;
    }
    if (g_edge_phase == GG_EDGE_PHASE_IDLE) {
        gg_edge_set_track_tap_enabled(false);
        return event;
    }

    if (type == kCGEventScrollWheel) {
        // 手势激活态屏蔽触屏驱动误转换的滚轮事件
        return (g_edge_phase == GG_EDGE_PHASE_ACTIVE || g_edge_phase == GG_EDGE_PHASE_FS_WAKE)
                   ? NULL
                   : event;
    }

    if (type == kCGEventRightMouseDown) {
        bool wasActive =
            (g_edge_phase == GG_EDGE_PHASE_ACTIVE || g_edge_phase == GG_EDGE_PHASE_FS_WAKE);
        uint32_t role = g_edge_active_role;
        CGPoint cur = g_edge_cur_pt;
        gg_edge_reset_state();
        if (wasActive) {
            gg_edge_push_event(GG_EV_EDGE_GESTURE_CANCEL, role, cur, true);
        }
        return event;
    }

    CGPoint pt = CGEventGetLocation(event);
    g_edge_cur_pt = pt;
    double dx = pt.x - g_edge_start_pt.x;
    double dy = pt.y - g_edge_start_pt.y;

    if (g_edge_phase == GG_EDGE_PHASE_CANDIDATE) {
        if (type == kCGEventLeftMouseUp) {
            // 快速轻点未构成手势：原坐标补发完整 LeftMouseDown + LeftMouseUp，Dock 与底部按钮 100% 正常点击
            CGPoint downPt = g_edge_start_pt;
            CGEventFlags fl = g_edge_start_flags;
            gg_edge_reset_state();
            gg_edge_replay_down_and_optional_second(downPt, true, kCGEventLeftMouseUp, pt, fl);
            return NULL;
        }

        if (type == kCGEventLeftMouseDragged || type == kCGEventMouseMoved) {
            uint32_t committedRole = 0;
            bool abortToNormalDrag = false;

            if (g_edge_cand_kind == GG_EDGE_CAND_BOTTOM) {
                if (dy <= -12.0 && fabs(dy) >= fabs(dx) * 0.82) {
                    committedRole = GG_EDGE_ROLE_BOTTOM_UP;
                } else if (fabs(dx) >= 16.0 && fabs(dx) > fabs(dy) * 1.35 && dy > -18.0) {
                    committedRole = GG_EDGE_ROLE_BOTTOM_HORIZ;
                } else if (dy >= 10.0) {
                    abortToNormalDrag = true;
                }
            }

            if (abortToNormalDrag) {
                CGPoint downPt = g_edge_start_pt;
                CGEventFlags fl = g_edge_start_flags;
                gg_edge_reset_state();
                gg_edge_replay_down_and_optional_second(downPt, true, kCGEventLeftMouseDragged, pt,
                                                        fl);
                return NULL;
            }

            if (committedRole != 0) {
                // 全屏防误触二次上拉：首次底部上拉仅唤醒高亮小白条，2.2 秒内二次上拉才真正触发
                if (committedRole == GG_EDGE_ROLE_BOTTOM_UP && g_edge_cfg_fs_double &&
                    g_front_window_is_fullscreen) {
                    CFAbsoluteTime nowTs = CFAbsoluteTimeGetCurrent();
                    if ((nowTs - g_edge_last_fs_wake_at) > 2.2) {
                        g_edge_last_fs_wake_at = nowTs;
                        g_edge_phase = GG_EDGE_PHASE_FS_WAKE;
                        g_edge_active_role = GG_EDGE_ROLE_FS_WAKE_HINT;
                        gg_edge_push_event(GG_EV_EDGE_GESTURE_BEGIN, GG_EDGE_ROLE_FS_WAKE_HINT, pt,
                                           true);
                        return NULL;
                    }
                }

                g_edge_phase = GG_EDGE_PHASE_ACTIVE;
                g_edge_active_role = committedRole;
                g_edge_hold_armed = false;
                g_edge_hold_fired = false;
                gg_edge_push_event(GG_EV_EDGE_GESTURE_BEGIN, committedRole, pt, false);
                gg_edge_push_event(GG_EV_EDGE_GESTURE_UPDATE, committedRole, pt, true);
                if (committedRole == GG_EDGE_ROLE_BOTTOM_UP) {
                    gg_edge_arm_bottom_hold_timer_if_needed(pt);
                }
                return NULL;
            }
        }
        return NULL;
    }

    if (g_edge_phase == GG_EDGE_PHASE_FS_WAKE) {
        if (type == kCGEventLeftMouseUp) {
            gg_edge_reset_state();
            gg_edge_push_event(GG_EV_EDGE_GESTURE_END, GG_EDGE_ROLE_FS_WAKE_HINT, pt, true);
        }
        return NULL;
    }

    if (g_edge_phase == GG_EDGE_PHASE_ACTIVE) {
        if (type == kCGEventLeftMouseDragged || type == kCGEventMouseMoved) {
            if (g_edge_active_role == GG_EDGE_ROLE_BOTTOM_UP) {
                gg_edge_arm_bottom_hold_timer_if_needed(pt);
            }
            gg_edge_push_event(GG_EV_EDGE_GESTURE_UPDATE, g_edge_active_role, pt, true);
            return NULL;
        }
        if (type == kCGEventLeftMouseUp) {
            uint32_t role = g_edge_active_role;
            bool holdFired = g_edge_hold_fired;
            uint8_t isTouch = g_edge_is_touch;
            CGPoint startPt = g_edge_start_pt;
            CGRect actScr = g_edge_active_screen;
            gg_edge_reset_state();

            GgMacRawEvent ev = {0};
            ev.kind = GG_EV_EDGE_GESTURE_END;
            ev.role = role;
            ev.global_x = pt.x;
            ev.global_y = pt.y;
            ev.local_x = actScr.origin.x;
            ev.local_y = actScr.origin.y;
            ev.delta_x = pt.x - startPt.x;
            ev.delta_y = pt.y - startPt.y;
            ev.width = (uint32_t)llround(fmax(actScr.size.width, 320.0));
            ev.height = (uint32_t)llround(fmax(actScr.size.height, 240.0));
            ev.flags = (isTouch & 1) | (holdFired ? 2 : 0);
            gg_rust_push_macos_event(ev);
            gg_post_wakeup_event();
            return NULL;
        }
    }

    return event;
}

static CGEventRef gg_edge_down_tap_cb(CGEventTapProxy proxy, CGEventType type, CGEventRef event,
                                      void *refcon) {
    (void)proxy;
    (void)refcon;
    if (type == kCGEventTapDisabledByTimeout || type == kCGEventTapDisabledByUserInput) {
        if (g_edge_cfg_enabled && g_edge_cfg_bottom && g_edge_down_tap != NULL) {
            CGEventTapEnable(g_edge_down_tap, true);
        }
        return event;
    }
    if (type != kCGEventLeftMouseDown || event == NULL) {
        return event;
    }
    if (!g_edge_cfg_enabled || !g_edge_cfg_bottom) {
        return event;
    }
    if (CGEventGetIntegerValueField(event, kCGEventSourceUserData) == GG_PASS_USER_DATA) {
        return event;
    }
    if (g_key_capture_active || g_touch_select_armed || g_touch_select_stroking ||
        g_sel_handle_dragging) {
        return event;
    }

    uint8_t isTouch = gg_cgevent_is_touch_or_tablet(event);
    if (g_edge_cfg_touch_only && !isTouch) {
        return event;
    }

    CGPoint pt = CGEventGetLocation(event);
    if (gg_point_in_live_panels(pt)) {
        return event;
    }

    CGRect hitScreen = CGRectZero;
    int candKind = gg_hit_test_edge_zone(pt, &hitScreen);
    if (candKind == GG_EDGE_CAND_NONE) {
        return event;
    }

    g_edge_phase = GG_EDGE_PHASE_CANDIDATE;
    g_edge_cand_kind = candKind;
    g_edge_active_role = 0;
    g_edge_start_pt = pt;
    g_edge_cur_pt = pt;
    g_edge_start_flags = CGEventGetFlags(event);
    g_edge_is_touch = isTouch;
    g_edge_active_screen = hitScreen;
    g_edge_hold_armed = false;
    g_edge_hold_fired = false;
    uint64_t stok = ++g_edge_session_token;
    gg_edge_set_track_tap_enabled(true);

    // 340ms 候选超时：若用户已有向内拉动趋势则继续等待，仅当原地按住不动时才无损补发按下事件给底层
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(340 * NSEC_PER_MSEC)),
                   dispatch_get_main_queue(), ^{
                       if (g_edge_phase == GG_EDGE_PHASE_CANDIDATE &&
                           g_edge_session_token == stok) {
                           CGPoint downPt = g_edge_start_pt;
                           CGPoint curPt = g_edge_cur_pt;
                           double mdx = curPt.x - downPt.x;
                           double mdy = curPt.y - downPt.y;
                           bool pullingInward =
                               (g_edge_cand_kind == GG_EDGE_CAND_BOTTOM && mdy <= -3.0);
                           if (pullingInward) {
                               return;
                           }
                           CGEventFlags fl = g_edge_start_flags;
                           bool moved = (mdx * mdx + mdy * mdy) > 2.25;
                           gg_edge_reset_state();
                           gg_edge_replay_down_and_optional_second(
                               downPt, moved, kCGEventLeftMouseDragged, curPt, fl);
                       }
                   });

    return NULL;
}

static void gg_apply_edge_taps_state(void) {
    bool wantActive = g_edge_cfg_enabled && g_edge_cfg_bottom && AXIsProcessTrusted();
    if (wantActive) {
        if (g_edge_screen_count == 0) {
            gg_refresh_cached_edge_screens();
        }
        if (g_edge_track_tap == NULL) {
            CGEventMask trackMask = CGEventMaskBit(kCGEventLeftMouseDragged) |
                                    CGEventMaskBit(kCGEventMouseMoved) |
                                    CGEventMaskBit(kCGEventLeftMouseUp) |
                                    CGEventMaskBit(kCGEventRightMouseDown) |
                                    CGEventMaskBit(kCGEventScrollWheel);
            g_edge_track_tap =
                CGEventTapCreate(kCGHIDEventTap, kCGHeadInsertEventTap, kCGEventTapOptionDefault,
                                 trackMask, gg_edge_track_tap_cb, NULL);
            if (g_edge_track_tap != NULL) {
                CGEventTapEnable(g_edge_track_tap, false);
                g_edge_track_tap_source =
                    CFMachPortCreateRunLoopSource(kCFAllocatorDefault, g_edge_track_tap, 0);
                if (g_edge_track_tap_source != NULL) {
                    CFRunLoopAddSource(CFRunLoopGetMain(), g_edge_track_tap_source,
                                       kCFRunLoopCommonModes);
                }
            }
        }
        if (g_edge_down_tap == NULL && g_edge_track_tap != NULL) {
            CGEventMask downMask = CGEventMaskBit(kCGEventLeftMouseDown);
            g_edge_down_tap =
                CGEventTapCreate(kCGHIDEventTap, kCGHeadInsertEventTap, kCGEventTapOptionDefault,
                                 downMask, gg_edge_down_tap_cb, NULL);
            if (g_edge_down_tap != NULL) {
                g_edge_down_tap_source =
                    CFMachPortCreateRunLoopSource(kCFAllocatorDefault, g_edge_down_tap, 0);
                if (g_edge_down_tap_source != NULL) {
                    CFRunLoopAddSource(CFRunLoopGetMain(), g_edge_down_tap_source,
                                       kCFRunLoopCommonModes);
                }
            }
        }
        if (g_edge_down_tap != NULL) {
            CGEventTapEnable(g_edge_down_tap, true);
        }
    } else {
        gg_edge_reset_state();
        if (g_edge_down_tap != NULL) {
            CGEventTapEnable(g_edge_down_tap, false);
        }
    }
}

void gg_macos_sync_edge_gesture_config(bool enabled, bool bottom_enabled, bool touch_only,
                                       bool fullscreen_double_swipe, uint32_t display_scope) {
    @autoreleasepool {
        g_edge_cfg_enabled = enabled;
        g_edge_cfg_bottom = bottom_enabled;
        g_edge_cfg_touch_only = touch_only;
        g_edge_cfg_fs_double = fullscreen_double_swipe;
        g_edge_cfg_display_scope = display_scope;
        gg_refresh_cached_edge_screens();
        gg_apply_edge_taps_state();
    }
}

void gg_macos_get_edge_home_screen_rect(uint32_t display_scope, double *out_x, double *out_y,
                                        double *out_w, double *out_h) {
    if (g_edge_screen_count == 0) {
        gg_refresh_cached_edge_screens();
    }
    CGRect chosen = CGRectMake(0.0, 0.0, 1440.0, 900.0);
    if (g_edge_screen_count > 0) {
        chosen = g_edge_screens[0].rect;
        if (display_scope == 1 && g_edge_screen_count > 1) {
            for (size_t i = 0; i < g_edge_screen_count; i++) {
                if (!g_edge_screens[i].is_primary) {
                    chosen = g_edge_screens[i].rect;
                    break;
                }
            }
        }
    }
    if (out_x) *out_x = chosen.origin.x;
    if (out_y) *out_y = chosen.origin.y;
    if (out_w) *out_w = chosen.size.width;
    if (out_h) *out_h = chosen.size.height;
}

size_t gg_macos_list_edge_screens(uint32_t display_scope, double *out_xywh4, size_t max_screens) {
    if (g_edge_screen_count == 0) {
        gg_refresh_cached_edge_screens();
    }
    uint32_t saved_scope = g_edge_cfg_display_scope;
    g_edge_cfg_display_scope = display_scope;
    size_t written = 0;
    for (size_t i = 0; i < g_edge_screen_count && written < max_screens; i++) {
        if (!gg_screen_matches_edge_scope(i)) continue;
        CGRect sr = g_edge_screens[i].rect;
        double mid_x = CGRectGetMidX(sr);
        double bot_y = CGRectGetMaxY(sr);
        // 剔除正下方紧邻另一块显示器的内部拼接边
        if (gg_point_in_any_other_cached_screen(CGPointMake(mid_x, bot_y + 8.0), i)) {
            continue;
        }
        if (out_xywh4 != NULL) {
            out_xywh4[written * 4 + 0] = sr.origin.x;
            out_xywh4[written * 4 + 1] = sr.origin.y;
            out_xywh4[written * 4 + 2] = sr.size.width;
            out_xywh4[written * 4 + 3] = sr.size.height;
        }
        written++;
    }
    g_edge_cfg_display_scope = saved_scope;
    return written;
}

// ====================== 物理按键录制与网页触屏单次划词拦截 ======================

static uint8_t gg_cg_flags_to_mod_bits(CGEventFlags flags) {
    uint8_t bits = 0;
    if (flags & kCGEventFlagMaskControl) bits |= 1;
    if (flags & kCGEventFlagMaskShift) bits |= 2;
    if (flags & kCGEventFlagMaskAlternate) bits |= 4;
    if (flags & kCGEventFlagMaskCommand) bits |= 8;
    return bits;
}

static bool gg_is_standalone_mod_cg_keycode(uint16_t kc) {
    return (kc == 54 || kc == 55 || kc == 56 || kc == 58 || kc == 59 || kc == 60 || kc == 61 ||
            kc == 62 || kc == 63);
}

static bool gg_mod_keycode_is_pressed(uint16_t kc, CGEventFlags flags) {
    switch (kc) {
        case 54:
        case 55:
            return (flags & kCGEventFlagMaskCommand) != 0;
        case 56:
        case 60:
            return (flags & kCGEventFlagMaskShift) != 0;
        case 58:
        case 61:
            return (flags & kCGEventFlagMaskAlternate) != 0;
        case 59:
        case 62:
            return (flags & kCGEventFlagMaskControl) != 0;
        case 63:
            return (flags & kCGEventFlagMaskSecondaryFn) != 0;
        default:
            return false;
    }
}

static CGEventRef gg_key_capture_tap_cb(CGEventTapProxy proxy, CGEventType type, CGEventRef event,
                                        void *refcon) {
    (void)proxy;
    (void)refcon;
    if (type == kCGEventTapDisabledByTimeout || type == kCGEventTapDisabledByUserInput) {
        if (g_key_capture_active && g_key_capture_tap != NULL) {
            CGEventTapEnable(g_key_capture_tap, true);
        }
        return event;
    }
    if (!g_key_capture_active || event == NULL) {
        return event;
    }

    uint16_t kc = (uint16_t)CGEventGetIntegerValueField(event, kCGKeyboardEventKeycode);
    CGEventFlags flags = CGEventGetFlags(event);

    if (type == kCGEventKeyDown) {
        g_key_capture_active = false;
        g_pending_capture_mod_kc = 0xFFFF;
        if (g_key_capture_tap != NULL) {
            CGEventTapEnable(g_key_capture_tap, false);
        }
        GgMacRawEvent ev = {0};
        ev.kind = GG_EV_KEY_CAPTURED;
        ev.width = (uint32_t)kc;
        ev.flags = gg_cg_flags_to_mod_bits(flags);
        gg_rust_push_macos_event(ev);
        gg_post_wakeup_event();
        return NULL;
    }

    if (type == kCGEventFlagsChanged && gg_is_standalone_mod_cg_keycode(kc)) {
        if (gg_mod_keycode_is_pressed(kc, flags)) {
            g_pending_capture_mod_kc = kc;
        } else if (g_pending_capture_mod_kc == kc) {
            g_key_capture_active = false;
            g_pending_capture_mod_kc = 0xFFFF;
            if (g_key_capture_tap != NULL) {
                CGEventTapEnable(g_key_capture_tap, false);
            }
            GgMacRawEvent ev = {0};
            ev.kind = GG_EV_KEY_CAPTURED;
            ev.width = (uint32_t)kc;
            ev.flags = 0;
            gg_rust_push_macos_event(ev);
            gg_post_wakeup_event();
            return NULL;
        }
    }
    return event;
}

void gg_macos_set_key_capture_active(bool active) {
    @autoreleasepool {
        if (active && !AXIsProcessTrusted()) {
            return;
        }
        g_pending_capture_mod_kc = 0xFFFF;
        if (active && g_key_capture_tap == NULL) {
            CGEventMask mask = CGEventMaskBit(kCGEventKeyDown) | CGEventMaskBit(kCGEventKeyUp) |
                               CGEventMaskBit(kCGEventFlagsChanged);
            g_key_capture_tap =
                CGEventTapCreate(kCGHIDEventTap, kCGHeadInsertEventTap, kCGEventTapOptionDefault,
                                 mask, gg_key_capture_tap_cb, NULL);
            if (g_key_capture_tap != NULL) {
                g_key_capture_tap_source =
                    CFMachPortCreateRunLoopSource(kCFAllocatorDefault, g_key_capture_tap, 0);
                if (g_key_capture_tap_source != NULL) {
                    CFRunLoopAddSource(CFRunLoopGetMain(), g_key_capture_tap_source,
                                       kCFRunLoopCommonModes);
                }
            }
        }
        g_key_capture_active = (active && g_key_capture_tap != NULL);
        if (g_key_capture_tap != NULL) {
            CGEventTapEnable(g_key_capture_tap, g_key_capture_active);
        }
    }
}

static CGEventRef gg_touch_select_tap_cb(CGEventTapProxy proxy, CGEventType type, CGEventRef event,
                                         void *refcon) {
    (void)proxy;
    (void)refcon;
    if (type == kCGEventTapDisabledByTimeout || type == kCGEventTapDisabledByUserInput) {
        if ((g_touch_select_armed || g_touch_select_stroking) && g_touch_select_tap != NULL) {
            CGEventTapEnable(g_touch_select_tap, true);
        }
        return event;
    }
    if ((!g_touch_select_armed && !g_touch_select_stroking) || event == NULL) {
        return event;
    }

    CGPoint pt = CGEventGetLocation(event);
    if (!g_touch_select_stroking && gg_point_in_live_panels(pt)) {
        return event;
    }

    if (type == kCGEventScrollWheel) {
        // 单次划词激活期间屏蔽触屏驱动误转换的滚轮事件，保证手指划过直接框选文字而不滚屏
        return NULL;
    }

    if (type == kCGEventLeftMouseDown) {
        g_touch_select_stroking = true;
        g_touch_select_max_dist = 0.0;
        NSRunningApplication *fApp = [[NSWorkspace sharedWorkspace] frontmostApplication];
        g_sel_anchors_pid = fApp ? fApp.processIdentifier : 0;
        g_sel_anchors_valid = true;
        g_sel_anchor_start = pt;
        g_sel_anchor_end = pt;
        CGEventSetIntegerValueField(event, kCGMouseEventClickState, 1);
        return event;
    }

    if (type == kCGEventLeftMouseDragged || (type == kCGEventMouseMoved && g_touch_select_stroking)) {
        if (g_touch_select_stroking) {
            double dx = pt.x - g_sel_anchor_start.x;
            double dy = pt.y - g_sel_anchor_start.y;
            double dist = sqrt(dx * dx + dy * dy);
            if (dist > g_touch_select_max_dist) {
                g_touch_select_max_dist = dist;
            }
            g_sel_anchor_end = pt;
            CGEventSetType(event, kCGEventLeftMouseDragged);
            CGEventSetIntegerValueField(event, kCGMouseEventClickState, 1);
        }
        return event;
    }

    if (type == kCGEventLeftMouseUp && g_touch_select_stroking) {
        bool wasShortTap = (g_touch_select_max_dist < 10.0);
        CGPoint tapPt = g_sel_anchor_start;
        g_sel_anchor_end = pt;
        g_touch_select_stroking = false;
        g_touch_select_armed = false;
        g_touch_select_has_active_range = true;
        if (g_touch_select_tap != NULL) {
            CGEventTapEnable(g_touch_select_tap, false);
        }

        if (wasShortTap) {
            // 手指轻点单词未滑动：自动补发双击以直接选中该词，并预设左右初始水滴锚点
            g_sel_anchor_start = CGPointMake(fmax(tapPt.x - 16.0, 4.0), tapPt.y);
            g_sel_anchor_end = CGPointMake(tapPt.x + 16.0, tapPt.y);
            dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(12 * NSEC_PER_MSEC)),
                           dispatch_get_main_queue(), ^{
                               CGEventRef dDown = CGEventCreateMouseEvent(
                                   gg_get_event_source(), kCGEventLeftMouseDown, tapPt,
                                   kCGMouseButtonLeft);
                               CGEventRef dUp = CGEventCreateMouseEvent(
                                   gg_get_event_source(), kCGEventLeftMouseUp, tapPt,
                                   kCGMouseButtonLeft);
                               if (dDown && dUp) {
                                   CGEventSetIntegerValueField(dDown, kCGEventSourceUserData,
                                                               GG_PASS_USER_DATA);
                                   CGEventSetIntegerValueField(dUp, kCGEventSourceUserData,
                                                               GG_PASS_USER_DATA);
                                   CGEventSetIntegerValueField(dDown, kCGMouseEventClickState, 2);
                                   CGEventSetIntegerValueField(dUp, kCGMouseEventClickState, 2);
                                   CGEventPost(kCGHIDEventTap, dDown);
                                   CGEventPost(kCGHIDEventTap, dUp);
                               }
                               if (dDown) CFRelease(dDown);
                               if (dUp) CFRelease(dUp);
                               GgMacRawEvent finEv = {0};
                               finEv.kind = GG_EV_TOUCH_SELECT_FINISHED;
                               gg_rust_push_macos_event(finEv);
                               gg_schedule_context_notify_with_settle(32, 135);
                           });
        } else {
            GgMacRawEvent finEv = {0};
            finEv.kind = GG_EV_TOUCH_SELECT_FINISHED;
            gg_rust_push_macos_event(finEv);
            gg_schedule_context_notify_with_settle(30, 125);
        }
        return event;
    }

    return event;
}

void gg_macos_set_touch_select_armed(bool armed) {
    @autoreleasepool {
        if (armed && !AXIsProcessTrusted()) {
            return;
        }
        if (armed && g_touch_select_tap == NULL) {
            CGEventMask mask = CGEventMaskBit(kCGEventLeftMouseDown) |
                               CGEventMaskBit(kCGEventLeftMouseDragged) |
                               CGEventMaskBit(kCGEventLeftMouseUp) |
                               CGEventMaskBit(kCGEventMouseMoved) |
                               CGEventMaskBit(kCGEventScrollWheel);
            g_touch_select_tap =
                CGEventTapCreate(kCGHIDEventTap, kCGHeadInsertEventTap, kCGEventTapOptionDefault,
                                 mask, gg_touch_select_tap_cb, NULL);
            if (g_touch_select_tap != NULL) {
                g_touch_select_tap_source =
                    CFMachPortCreateRunLoopSource(kCFAllocatorDefault, g_touch_select_tap, 0);
                if (g_touch_select_tap_source != NULL) {
                    CFRunLoopAddSource(CFRunLoopGetMain(), g_touch_select_tap_source,
                                       kCFRunLoopCommonModes);
                }
            }
        }
        g_touch_select_stroking = false;
        g_touch_select_armed = (armed && g_touch_select_tap != NULL);
        if (g_touch_select_tap != NULL) {
            CGEventTapEnable(g_touch_select_tap, g_touch_select_armed);
        }
    }
}

bool gg_macos_get_touch_select_armed(void) {
    return g_touch_select_armed;
}

void gg_macos_clear_touch_select_range(void) {
    g_touch_select_has_active_range = false;
    g_sel_anchors_valid = false;
}

void gg_macos_selection_drag_begin(double anchor_x, double anchor_y, double target_x,
                                   double target_y, bool dragging_start) {
    g_sel_handle_dragging = true;
    CGPoint anc = gg_clamp_to_displays(anchor_x, anchor_y);
    CGPoint tgt = gg_clamp_to_displays(target_x, target_y);
    NSRunningApplication *fApp = [[NSWorkspace sharedWorkspace] frontmostApplication];
    g_sel_anchors_pid = fApp ? fApp.processIdentifier : 0;
    g_sel_anchors_valid = true;
    if (dragging_start) {
        g_sel_anchor_end = anc;
        g_sel_anchor_start = tgt;
    } else {
        g_sel_anchor_start = anc;
        g_sel_anchor_end = tgt;
    }

    CGEventRef downEv = CGEventCreateMouseEvent(gg_get_event_source(), kCGEventLeftMouseDown, anc,
                                                kCGMouseButtonLeft);
    if (downEv != NULL) {
        CGEventSetIntegerValueField(downEv, kCGEventSourceUserData, GG_PASS_USER_DATA);
        CGEventSetIntegerValueField(downEv, kCGMouseEventClickState, 1);
        CGEventPost(kCGHIDEventTap, downEv);
        CFRelease(downEv);
    }
    CGEventRef dragEv = CGEventCreateMouseEvent(gg_get_event_source(), kCGEventLeftMouseDragged,
                                                tgt, kCGMouseButtonLeft);
    if (dragEv != NULL) {
        CGEventSetIntegerValueField(dragEv, kCGEventSourceUserData, GG_PASS_USER_DATA);
        CGEventSetIntegerValueField(dragEv, kCGMouseEventClickState, 1);
        CGEventPost(kCGHIDEventTap, dragEv);
        CFRelease(dragEv);
    }
}

void gg_macos_selection_drag_move(double target_x, double target_y, bool dragging_start) {
    CGPoint tgt = gg_clamp_to_displays(target_x, target_y);
    if (dragging_start) {
        g_sel_anchor_start = tgt;
    } else {
        g_sel_anchor_end = tgt;
    }
    CGEventRef dragEv = CGEventCreateMouseEvent(gg_get_event_source(), kCGEventLeftMouseDragged,
                                                tgt, kCGMouseButtonLeft);
    if (dragEv != NULL) {
        CGEventSetIntegerValueField(dragEv, kCGEventSourceUserData, GG_PASS_USER_DATA);
        CGEventSetIntegerValueField(dragEv, kCGMouseEventClickState, 1);
        CGEventPost(kCGHIDEventTap, dragEv);
        CFRelease(dragEv);
    }
}

void gg_macos_selection_drag_end(double target_x, double target_y, bool dragging_start) {
    CGPoint tgt = gg_clamp_to_displays(target_x, target_y);
    if (dragging_start) {
        g_sel_anchor_start = tgt;
    } else {
        g_sel_anchor_end = tgt;
    }
    CGEventRef upEv =
        CGEventCreateMouseEvent(gg_get_event_source(), kCGEventLeftMouseUp, tgt, kCGMouseButtonLeft);
    if (upEv != NULL) {
        CGEventSetIntegerValueField(upEv, kCGEventSourceUserData, GG_PASS_USER_DATA);
        CGEventSetIntegerValueField(upEv, kCGMouseEventClickState, 1);
        CGEventPost(kCGHIDEventTap, upEv);
        CFRelease(upEv);
    }
    g_sel_handle_dragging = false;
    g_touch_select_has_active_range = true;
    gg_schedule_context_notify_with_settle(35, 130);
}
