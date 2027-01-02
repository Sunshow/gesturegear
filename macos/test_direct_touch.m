// Exercise the real AppKit queue on the main thread, without posting mouse
// events, displaying a window, or granting the test Accessibility permissions.
#import "../src/macos_bridge.m"
#import <IOKit/hidsystem/ev_keymap.h>

#define MAX_RECORDED_EVENTS 64
static GgMacRawEvent g_recorded[MAX_RECORDED_EVENTS];
static size_t g_recorded_count = 0;

void gg_rust_push_macos_event(GgMacRawEvent ev) {
    if (g_recorded_count < MAX_RECORDED_EVENTS) {
        g_recorded[g_recorded_count++] = ev;
    }
}

void gg_rust_request_stop(void) {}
bool gg_rust_is_autostart_enabled(void) { return false; }

static void clear_recorded_events(void) {
    g_recorded_count = 0;
}

static bool drain_wakeups(size_t expected_count) {
    for (size_t i = 0; i < expected_count; ++i) {
        NSEvent *wake = [NSApp nextEventMatchingMask:NSEventMaskApplicationDefined
                                           untilDate:[NSDate dateWithTimeIntervalSinceNow:2.0]
                                              inMode:NSDefaultRunLoopMode
                                             dequeue:YES];
        if (!wake) {
            fprintf(stderr, "Missing wakeup %zu of %zu\n", i + 1, expected_count);
            return false;
        }
    }
    NSEvent *extra = [NSApp nextEventMatchingMask:NSEventMaskApplicationDefined
                                        untilDate:[NSDate distantPast]
                                           inMode:NSDefaultRunLoopMode
                                          dequeue:YES];
    if (extra != nil) {
        fprintf(stderr, "Unexpected extra wakeup event\n");
        return false;
    }
    return true;
}

// Distinct identity wrapper whose pointer address changes across callbacks while
// value equality (-isEqual: / -hash / -copyWithZone:) identifies the same finger.
@interface TestIdentity : NSObject <NSCopying>
@property(nonatomic, assign) NSInteger slot;
+ (instancetype)withSlot:(NSInteger)slot;
@end

@implementation TestIdentity
+ (instancetype)withSlot:(NSInteger)slot {
    TestIdentity *ident = [[TestIdentity alloc] init];
    ident.slot = slot;
    return ident;
}
- (id)copyWithZone:(NSZone *)zone {
    (void)zone;
    return [TestIdentity withSlot:self.slot];
}
- (BOOL)isEqual:(id)object {
    if (![object isKindOfClass:[TestIdentity class]]) return NO;
    return self.slot == ((TestIdentity *)object).slot;
}
- (NSUInteger)hash {
    return (NSUInteger)(self.slot * 2654435761ULL);
}
@end

// One simulated finger. AppKit supplies the touch and its containing event.
@interface TestContact : NSObject
@property(nonatomic, strong) id<NSObject, NSCopying> contactId;
@property(nonatomic, assign) NSTouchPhase phase;
@property(nonatomic, assign) NSTouchType touchType;
@property(nonatomic, assign) NSPoint point;
+ (instancetype)contactWithId:(id<NSObject, NSCopying>)ident
                        phase:(NSTouchPhase)phase
                        point:(NSPoint)pt;
@end

@implementation TestContact
+ (instancetype)contactWithId:(id<NSObject, NSCopying>)ident
                        phase:(NSTouchPhase)phase
                        point:(NSPoint)pt {
    TestContact *c = [TestContact new];
    c.contactId = ident;
    c.phase = phase;
    c.touchType = NSTouchTypeDirect;
    c.point = pt;
    return c;
}
- (NSTouchType)type {
    return self.touchType;
}
- (id<NSObject, NSCopying>)identity {
    return self.contactId ?: @1;
}
- (NSPoint)locationInView:(NSView *)view {
    (void)view;
    return self.point;
}
- (NSSet *)touchesMatchingPhase:(NSTouchPhase)phase inView:(NSView *)view {
    (void)view;
    return (phase & self.phase) ? [NSSet setWithObject:self] : [NSSet set];
}
@end

// Multi-contact simulated NSEvent container.
@interface TestTouchEvent : NSObject
@property(nonatomic, copy) NSArray<TestContact *> *contacts;
+ (instancetype)eventWithContacts:(NSArray<TestContact *> *)contacts;
@end

@implementation TestTouchEvent
+ (instancetype)eventWithContacts:(NSArray<TestContact *> *)contacts {
    TestTouchEvent *ev = [TestTouchEvent new];
    ev.contacts = contacts;
    return ev;
}
- (NSSet *)touchesMatchingPhase:(NSTouchPhase)phase inView:(NSView *)view {
    (void)view;
    NSMutableSet *matched = [NSMutableSet set];
    for (TestContact *c in self.contacts) {
        if ((c.phase & phase) != 0) {
            [matched addObject:c];
        }
    }
    return matched;
}
@end

static const GgMacRawEvent *find_event_by_touch_id(int32_t tid) {
    for (size_t i = 0; i < g_recorded_count; ++i) {
        if (g_recorded[i].touch_id == tid) {
            return &g_recorded[i];
        }
    }
    return NULL;
}

static const GgMacRawEvent *find_event_by_local_x(double lx) {
    for (size_t i = 0; i < g_recorded_count; ++i) {
        if (fabs(g_recorded[i].local_x - lx) < 0.01) {
            return &g_recorded[i];
        }
    }
    return NULL;
}

int main(void) {
    @autoreleasepool {
        [NSApplication sharedApplication];
        [NSApp setActivationPolicy:NSApplicationActivationPolicyProhibited];

        // The direct-touch arrow can extend past an edge. Clamp the hotspot,
        // never the image origin, and keep the same top-left convention on lift.
        NSCursor *arrow = NSCursor.arrowCursor;
        CGPoint target = CGPointMake(-201.25, 0.25);
        CGPoint origin = gg_direct_cursor_origin(arrow, target);
        if (fabs(origin.x + arrow.hotSpot.x - target.x) > 0.5 ||
            fabs(origin.y + arrow.hotSpot.y - target.y) > 0.5 ||
            arrow.image.size.width <= 0 || arrow.image.size.height <= 0) {
            fprintf(stderr, "Direct-touch arrow missed its hotspot\n");
            return 1;
        }

        // Verify the AppKit → CoreGraphics media event without posting it to the system.
        for (int i = 0; i < 3; ++i) {
            CGEventRef event = gg_media_key_event(NX_KEYTYPE_BRIGHTNESS_DOWN, i != 2, i == 1,
                                                  NX_SHIFTMASK | NX_SECONDARYFNMASK);
            NSEvent *roundtrip = event ? [NSEvent eventWithCGEvent:event] : nil;
            NSInteger state = i == 2 ? 0x0b00 : (i == 1 ? 0x0a01 : 0x0a00);
            if (roundtrip.type != NSEventTypeSystemDefined ||
                roundtrip.subtype != NX_SUBTYPE_AUX_CONTROL_BUTTONS ||
                roundtrip.data1 != ((NX_KEYTYPE_BRIGHTNESS_DOWN << 16) | state) ||
                (roundtrip.modifierFlags & (NX_SHIFTMASK | NX_SECONDARYFNMASK)) != NX_SHIFTMASK) {
                fprintf(stderr, "Incorrect media key state %ld (data1=%lx)\n",
                        (long)state, (long)roundtrip.data1);
                return 1;
            }
        }

        // 1. Verify Carbon SecureEventInput linkage and C-level pasteboard firewall under secure input.
        (void)gg_macos_is_secure_event_input_enabled();
        NSInteger before_cc = [NSPasteboard generalPasteboard].changeCount;
        g_last_queried_secure_input = true;
        bool pasted_under_secure = gg_macos_commit_text_utf8((const uint8_t *)"secret", 6);
        g_last_queried_secure_input = false;
        if (pasted_under_secure || [NSPasteboard generalPasteboard].changeCount != before_cc) {
            fprintf(stderr, "gg_macos_commit_text_utf8 must reject pasteboard writes during secure input\n");
            return 1;
        }

        // A private pasteboard keeps the user's clipboard untouched.
        NSPasteboard *pb = [NSPasteboard pasteboardWithUniqueName];
        [pb clearContents];
        [pb setData:[NSData data] forType:NSPasteboardTypePNG];
        GgMacScreenshotStatus baseline = gg_screenshot_status(pb, -1);
        bool oldImage = gg_screenshot_status(pb, baseline.change_count).new_image;
        [pb clearContents];
        [pb setString:@"plain text" forType:NSPasteboardTypeString];
        bool text = gg_screenshot_status(pb, baseline.change_count).new_image;
        [pb clearContents];
        [pb setData:[NSData data] forType:NSPasteboardTypeTIFF];
        bool newImage = gg_screenshot_status(pb, baseline.change_count).new_image;
        [pb releaseGlobally];
        if (oldImage || text || !newImage) {
            fprintf(stderr, "Incorrect screenshot pasteboard change detection\n");
            return 1;
        }

        // 2. Single-finger direct touch lifecycle regression.
        GGView *view = [[GGView alloc] initWithFrame:NSMakeRect(0, 0, 120, 120)];
        view.role = 2;
        view.winId = 10;
        GGDirectTouch *recognizer = [[GGDirectTouch alloc] initWithTarget:nil action:nil];
        recognizer.allowedTouchTypes = NSTouchTypeMaskDirect;
        [view addGestureRecognizer:recognizer];

        const uint32_t expected[] = {GG_EV_MOUSE_DOWN, GG_EV_MOUSE_DRAGGED, GG_EV_MOUSE_UP,
                                     GG_EV_MOUSE_DOWN, GG_EV_TOUCH_CANCEL};
        int32_t tracked_single_tid = 0;
        for (size_t i = 0; i < sizeof(expected) / sizeof(expected[0]); ++i) {
            uint32_t kind = expected[i];
            clear_recorded_events();
            TestContact *contact = [TestContact contactWithId:[TestIdentity withSlot:1]
                                                        phase:NSTouchPhaseBegan
                                                        point:NSMakePoint(30, 30)];
            dispatch_async(dispatch_get_main_queue(), ^{
                switch (kind) {
                    case GG_EV_MOUSE_DOWN:
                        contact.phase = NSTouchPhaseBegan;
                        [recognizer touchesBeganWithEvent:(id)contact];
                        break;
                    case GG_EV_MOUSE_DRAGGED:
                        contact.phase = NSTouchPhaseMoved;
                        [recognizer touchesMovedWithEvent:(id)contact];
                        break;
                    case GG_EV_MOUSE_UP:
                        contact.phase = NSTouchPhaseEnded;
                        [recognizer touchesEndedWithEvent:(id)contact];
                        break;
                    case GG_EV_TOUCH_CANCEL:
                        contact.phase = NSTouchPhaseCancelled;
                        [recognizer touchesCancelledWithEvent:(id)contact];
                        break;
                }
            });
            if (!drain_wakeups(1) || g_recorded_count != 1) {
                fprintf(stderr, "Missing direct touch or wakeup for single kind %u\n", kind);
                return 1;
            }
            GgMacRawEvent ev = g_recorded[0];
            if ((ev.flags & GG_DIRECT_TOUCH) == 0 || ev.kind != kind || ev.touch_id <= 0) {
                fprintf(stderr, "Invalid single direct touch payload kind=%u tid=%d\n", ev.kind,
                        ev.touch_id);
                return 1;
            }
            if (kind == GG_EV_MOUSE_DOWN) {
                if (ev.touch_id <= tracked_single_tid) {
                    fprintf(stderr, "Direct touch_id must increase monotonically (%d <= %d)\n",
                            ev.touch_id, tracked_single_tid);
                    return 1;
                }
                tracked_single_tid = ev.touch_id;
            } else if (ev.touch_id != tracked_single_tid) {
                fprintf(stderr, "Single finger touch_id drifted (%d != %d)\n", ev.touch_id,
                        tracked_single_tid);
                return 1;
            }
        }

        // 3. Concurrent 3-finger direct multitouch (@1, @2, @3) on a fresh recognizer
        //    (direct method invocation bypasses AppKit's window reset observer), strict
        //    NSTouchTypeIndirect filtering, distinct TestIdentity allocations per callback,
        //    out-of-order release, and per-contact cancellation.
        GGView *multiView = [[GGView alloc] initWithFrame:NSMakeRect(0, 0, 120, 120)];
        multiView.role = 2;
        multiView.winId = 11;
        GGDirectTouch *multiRecognizer = [[GGDirectTouch alloc] initWithTarget:nil action:nil];
        multiRecognizer.allowedTouchTypes = NSTouchTypeMaskDirect;
        [multiView addGestureRecognizer:multiRecognizer];

        clear_recorded_events();
        dispatch_async(dispatch_get_main_queue(), ^{
            TestContact *c1 = [TestContact contactWithId:[TestIdentity withSlot:1]
                                                   phase:NSTouchPhaseBegan
                                                   point:NSMakePoint(15, 20)];
            TestContact *c2 = [TestContact contactWithId:[TestIdentity withSlot:2]
                                                   phase:NSTouchPhaseBegan
                                                   point:NSMakePoint(55, 20)];
            TestContact *indirect = [TestContact contactWithId:[TestIdentity withSlot:99]
                                                         phase:NSTouchPhaseBegan
                                                         point:NSMakePoint(85, 20)];
            indirect.touchType = NSTouchTypeIndirect;
            TestTouchEvent *ev12 = [TestTouchEvent eventWithContacts:@[ c1, c2, indirect ]];
            [multiRecognizer touchesBeganWithEvent:(id)ev12];
        });
        if (!drain_wakeups(2) || g_recorded_count != 2 ||
            [multiRecognizer activeContactCount] != 2) {
            fprintf(stderr, "Expected 2 direct Began events (indirect must be ignored), got %zu\n",
                    g_recorded_count);
            return 1;
        }
        const GgMacRawEvent *b1 = find_event_by_local_x(15.0);
        const GgMacRawEvent *b2 = find_event_by_local_x(55.0);
        if (!b1 || !b2 || b1->kind != GG_EV_MOUSE_DOWN || b2->kind != GG_EV_MOUSE_DOWN ||
            b1->touch_id <= 0 || b2->touch_id <= 0 || b1->touch_id == b2->touch_id) {
            fprintf(stderr, "Concurrent Began failed to assign distinct positive touch_ids\n");
            return 1;
        }
        int32_t tid1 = b1->touch_id;
        int32_t tid2 = b2->touch_id;

        // Add 3rd concurrent finger (@3) while @1 and @2 remain active.
        clear_recorded_events();
        dispatch_async(dispatch_get_main_queue(), ^{
            TestContact *s1 = [TestContact contactWithId:[TestIdentity withSlot:1]
                                                   phase:NSTouchPhaseStationary
                                                   point:NSMakePoint(15, 20)];
            TestContact *s2 = [TestContact contactWithId:[TestIdentity withSlot:2]
                                                   phase:NSTouchPhaseStationary
                                                   point:NSMakePoint(55, 20)];
            TestContact *c3 = [TestContact contactWithId:[TestIdentity withSlot:3]
                                                   phase:NSTouchPhaseBegan
                                                   point:NSMakePoint(95, 20)];
            [multiRecognizer
                touchesBeganWithEvent:(id)[TestTouchEvent eventWithContacts:@[ s1, s2, c3 ]]];
        });
        if (!drain_wakeups(1) || g_recorded_count != 1 ||
            [multiRecognizer activeContactCount] != 3) {
            fprintf(stderr, "Expected 3rd concurrent finger wakeup\n");
            return 1;
        }
        int32_t tid3 = g_recorded[0].touch_id;
        if (g_recorded[0].kind != GG_EV_MOUSE_DOWN || tid3 <= tid1 || tid3 <= tid2) {
            fprintf(stderr, "3rd finger received invalid touch_id %d (tid1=%d tid2=%d)\n", tid3,
                    tid1, tid2);
            return 1;
        }

        // Move @1 and @3 simultaneously using newly allocated TestIdentity instances.
        clear_recorded_events();
        dispatch_async(dispatch_get_main_queue(), ^{
            TestContact *m1 = [TestContact contactWithId:[TestIdentity withSlot:1]
                                                   phase:NSTouchPhaseMoved
                                                   point:NSMakePoint(22, 40)];
            TestContact *s2 = [TestContact contactWithId:[TestIdentity withSlot:2]
                                                   phase:NSTouchPhaseStationary
                                                   point:NSMakePoint(55, 20)];
            TestContact *m3 = [TestContact contactWithId:[TestIdentity withSlot:3]
                                                   phase:NSTouchPhaseMoved
                                                   point:NSMakePoint(102, 45)];
            [multiRecognizer
                touchesMovedWithEvent:(id)[TestTouchEvent eventWithContacts:@[ m1, s2, m3 ]]];
        });
        if (!drain_wakeups(2) || g_recorded_count != 2) {
            fprintf(stderr, "Expected 2 concurrent Moved wakeups, got %zu\n", g_recorded_count);
            return 1;
        }
        const GgMacRawEvent *mv1 = find_event_by_touch_id(tid1);
        const GgMacRawEvent *mv3 = find_event_by_touch_id(tid3);
        if (!mv1 || !mv3 || mv1->kind != GG_EV_MOUSE_DRAGGED || mv3->kind != GG_EV_MOUSE_DRAGGED ||
            fabs(mv1->local_x - 22.0) > 0.01 || fabs(mv3->local_x - 102.0) > 0.01) {
            fprintf(stderr, "Concurrent Moved events carried wrong touch_id or coordinates\n");
            return 1;
        }

        // Out-of-order release: lift @2 first while @1 and @3 stay down.
        clear_recorded_events();
        dispatch_async(dispatch_get_main_queue(), ^{
            TestContact *s1 = [TestContact contactWithId:[TestIdentity withSlot:1]
                                                   phase:NSTouchPhaseStationary
                                                   point:NSMakePoint(22, 40)];
            TestContact *e2 = [TestContact contactWithId:[TestIdentity withSlot:2]
                                                   phase:NSTouchPhaseEnded
                                                   point:NSMakePoint(55, 20)];
            TestContact *s3 = [TestContact contactWithId:[TestIdentity withSlot:3]
                                                   phase:NSTouchPhaseStationary
                                                   point:NSMakePoint(102, 45)];
            [multiRecognizer
                touchesEndedWithEvent:(id)[TestTouchEvent eventWithContacts:@[ s1, e2, s3 ]]];
        });
        if (!drain_wakeups(1) || g_recorded_count != 1 || g_recorded[0].kind != GG_EV_MOUSE_UP ||
            g_recorded[0].touch_id != tid2) {
            fprintf(stderr, "Out-of-order Ended for @2 failed\n");
            return 1;
        }
        if ([multiRecognizer activeContactCount] != 2 ||
            multiRecognizer.state == NSGestureRecognizerStateEnded ||
            multiRecognizer.state == NSGestureRecognizerStateCancelled) {
            fprintf(stderr, "Recognizer must not transition to Ended while @1 and @3 remain active\n");
            return 1;
        }

        // Cancel @3 individually while @1 remains touching.
        clear_recorded_events();
        dispatch_async(dispatch_get_main_queue(), ^{
            TestContact *s1 = [TestContact contactWithId:[TestIdentity withSlot:1]
                                                   phase:NSTouchPhaseStationary
                                                   point:NSMakePoint(22, 40)];
            TestContact *x3 = [TestContact contactWithId:[TestIdentity withSlot:3]
                                                   phase:NSTouchPhaseCancelled
                                                   point:NSMakePoint(102, 45)];
            [multiRecognizer
                touchesCancelledWithEvent:(id)[TestTouchEvent eventWithContacts:@[ s1, x3 ]]];
        });
        if (!drain_wakeups(1) || g_recorded_count != 1 ||
            g_recorded[0].kind != GG_EV_TOUCH_CANCEL || g_recorded[0].touch_id != tid3 ||
            [multiRecognizer activeContactCount] != 1 ||
            multiRecognizer.state == NSGestureRecognizerStateEnded ||
            multiRecognizer.state == NSGestureRecognizerStateCancelled) {
            fprintf(stderr, "Per-contact Cancel for @3 failed\n");
            return 1;
        }

        // @1 must still be alive after @2 ended and @3 cancelled: move and release @1.
        clear_recorded_events();
        dispatch_async(dispatch_get_main_queue(), ^{
            TestContact *m1 = [TestContact contactWithId:[TestIdentity withSlot:1]
                                                   phase:NSTouchPhaseMoved
                                                   point:NSMakePoint(30, 60)];
            [multiRecognizer touchesMovedWithEvent:(id)m1];
            TestContact *e1 = [TestContact contactWithId:[TestIdentity withSlot:1]
                                                   phase:NSTouchPhaseEnded
                                                   point:NSMakePoint(30, 60)];
            [multiRecognizer touchesEndedWithEvent:(id)e1];
        });
        if (!drain_wakeups(2) || g_recorded_count != 2 ||
            [multiRecognizer activeContactCount] != 0 ||
            g_recorded[0].kind != GG_EV_MOUSE_DRAGGED || g_recorded[0].touch_id != tid1 ||
            g_recorded[1].kind != GG_EV_MOUSE_UP || g_recorded[1].touch_id != tid1) {
            fprintf(stderr, "Remaining finger @1 failed to continue after @2/@3 finished\n");
            return 1;
        }

        // 4. Cross-panel simultaneous direct touches (Keyboard + Trackpad), view hide
        //    multi-touch cancel cleanup, and synthetic mouse deduplication window.
        GGPanel *kbPanel = [[GGPanel alloc] initWithContentRect:NSMakeRect(0, 0, 200, 100)
                                                      styleMask:NSWindowStyleMaskBorderless |
                                                                NSWindowStyleMaskNonactivatingPanel
                                                        backing:NSBackingStoreBuffered
                                                          defer:NO];
        GGView *kbView = [[GGView alloc] initWithFrame:NSMakeRect(0, 0, 200, 100)];
        kbView.role = 3; // Keyboard
        kbView.winId = 101;
        GGDirectTouch *kbRec = [[GGDirectTouch alloc] initWithTarget:nil action:nil];
        kbRec.allowedTouchTypes = NSTouchTypeMaskDirect;
        [kbView addGestureRecognizer:kbRec];
        [kbPanel setContentView:kbView];

        GGPanel *tpPanel = [[GGPanel alloc] initWithContentRect:NSMakeRect(240, 0, 180, 120)
                                                      styleMask:NSWindowStyleMaskBorderless |
                                                                NSWindowStyleMaskNonactivatingPanel
                                                        backing:NSBackingStoreBuffered
                                                          defer:NO];
        GGView *tpView = [[GGView alloc] initWithFrame:NSMakeRect(0, 0, 180, 120)];
        tpView.role = 2; // Trackpad
        tpView.winId = 202;
        GGDirectTouch *tpRec = [[GGDirectTouch alloc] initWithTarget:nil action:nil];
        tpRec.allowedTouchTypes = NSTouchTypeMaskDirect;
        [tpView addGestureRecognizer:tpRec];
        [tpPanel setContentView:tpView];

        clear_recorded_events();
        dispatch_async(dispatch_get_main_queue(), ^{
            TestContact *kShift = [TestContact contactWithId:@10
                                                       phase:NSTouchPhaseBegan
                                                       point:NSMakePoint(18, 50)];
            TestContact *kKey = [TestContact contactWithId:@11
                                                     phase:NSTouchPhaseBegan
                                                     point:NSMakePoint(72, 50)];
            [kbRec touchesBeganWithEvent:(id)[TestTouchEvent eventWithContacts:@[ kShift, kKey ]]];

            TestContact *tPad = [TestContact contactWithId:@20
                                                     phase:NSTouchPhaseBegan
                                                     point:NSMakePoint(90, 60)];
            [tpRec touchesBeganWithEvent:(id)tPad];
        });
        if (!drain_wakeups(3) || g_recorded_count != 3) {
            fprintf(stderr, "Cross-panel concurrent Began failed (got %zu)\n", g_recorded_count);
            return 1;
        }
        int32_t kbTidA = find_event_by_local_x(18.0)->touch_id;
        int32_t kbTidB = find_event_by_local_x(72.0)->touch_id;
        int32_t tpTid = find_event_by_local_x(90.0)->touch_id;
        if (kbTidA <= 0 || kbTidB <= 0 || tpTid <= 0 || kbTidA == kbTidB || kbTidA == tpTid ||
            kbTidB == tpTid) {
            fprintf(stderr, "Cross-panel touch_ids collided (%d, %d, %d)\n", kbTidA, kbTidB, tpTid);
            return 1;
        }

        // Changing opacity must preserve both fingers and the panel's input behavior.
        for (NSNumber *value in @[@0.6, @0.2, @1.0]) {
            gg_macos_window_set_opacity((__bridge void *)kbPanel, value.doubleValue);
            if (fabs(kbPanel.alphaValue - value.doubleValue) > 0.001 ||
                kbPanel.ignoresMouseEvents || kbPanel.canBecomeKeyWindow || kbPanel.visible ||
                [kbRec activeContactCount] != 2 || [tpRec activeContactCount] != 1) {
                fprintf(stderr, "Unexpected panel opacity or input behavior\n");
                return 1;
            }
        }

        // Synthetic mouseDown/mouseDragged/mouseUp during active direct touch must be dropped.
        clear_recorded_events();
        NSEvent *synthDown = [NSEvent mouseEventWithType:NSEventTypeLeftMouseDown
                                                location:NSMakePoint(40, 40)
                                           modifierFlags:0
                                               timestamp:0
                                            windowNumber:tpPanel.windowNumber
                                                 context:nil
                                             eventNumber:1
                                              clickCount:1
                                                pressure:1.0];
        NSEvent *synthDrag = [NSEvent mouseEventWithType:NSEventTypeLeftMouseDragged
                                                location:NSMakePoint(50, 45)
                                           modifierFlags:0
                                               timestamp:0
                                            windowNumber:tpPanel.windowNumber
                                                 context:nil
                                             eventNumber:1
                                              clickCount:1
                                                pressure:1.0];
        NSEvent *synthUp = [NSEvent mouseEventWithType:NSEventTypeLeftMouseUp
                                              location:NSMakePoint(50, 45)
                                         modifierFlags:0
                                             timestamp:0
                                          windowNumber:tpPanel.windowNumber
                                               context:nil
                                           eventNumber:1
                                            clickCount:1
                                              pressure:0.0];
        [tpView mouseDown:synthDown];
        [tpView mouseDragged:synthDrag];
        [tpView mouseUp:synthUp];
        if (g_recorded_count != 0) {
            fprintf(stderr, "Synthetic mouse events leaked while direct touches were active\n");
            return 1;
        }

        // Hiding kbView must emit GG_EV_TOUCH_CANCEL for both kbTidA and kbTidB without
        // disturbing tpTid on tpView.
        clear_recorded_events();
        dispatch_async(dispatch_get_main_queue(), ^{
            [kbView setHidden:YES];
        });
        if (!drain_wakeups(2) || g_recorded_count != 2) {
            fprintf(stderr, "Hiding kbView must cancel all 2 active keyboard contacts, got %zu\n",
                    g_recorded_count);
            return 1;
        }
        if (g_recorded[0].kind != GG_EV_TOUCH_CANCEL || g_recorded[1].kind != GG_EV_TOUCH_CANCEL ||
            !find_event_by_touch_id(kbTidA) || !find_event_by_touch_id(kbTidB)) {
            fprintf(stderr, "Hiding kbView cancelled wrong contacts\n");
            return 1;
        }

        // A missing up must not leave a phantom finger suppressing all future mouse input.
        clear_recorded_events();
        TestContact *lost = [TestContact contactWithId:@21 phase:NSTouchPhaseBegan
                                                point:NSMakePoint(60, 35)];
        [tpRec touchesBeganWithEvent:(id)lost];
        if (!drain_wakeups(1) || g_recorded_count != 1 || [tpRec activeContactCount] != 2) {
            fprintf(stderr, "Failed to set up interrupted drag\n");
            return 1;
        }
        int32_t lostId = g_recorded[0].touch_id;
        clear_recorded_events();
        gg_macos_cancel_direct_touch((__bridge void *)tpPanel, lostId);
        gg_macos_cancel_direct_touch((__bridge void *)tpPanel, lostId);
        lost.phase = NSTouchPhaseEnded;
        [tpRec touchesEndedWithEvent:(id)lost];
        if (!drain_wakeups(1) || g_recorded_count != 1 ||
            g_recorded[0].kind != GG_EV_TOUCH_CANCEL || g_recorded[0].touch_id != lostId ||
            [tpRec activeContactCount] != 1 || g_active_direct_touch_count != 1) {
            fprintf(stderr, "Drag cleanup must forget exactly the lost contact\n");
            return 1;
        }

        // Finish tpTid on tpView and verify 150ms post-touch synthetic mouse suppression window.
        clear_recorded_events();
        dispatch_async(dispatch_get_main_queue(), ^{
            TestContact *tEnd = [TestContact contactWithId:@20
                                                     phase:NSTouchPhaseEnded
                                                     point:NSMakePoint(90, 60)];
            [tpRec touchesEndedWithEvent:(id)tEnd];
        });
        if (!drain_wakeups(1) || g_recorded_count != 1 || g_recorded[0].kind != GG_EV_MOUSE_UP ||
            g_recorded[0].touch_id != tpTid) {
            fprintf(stderr, "Trackpad finger failed to finish cleanly\n");
            return 1;
        }

        clear_recorded_events();
        [tpView mouseDown:synthDown];
        [tpView mouseUp:synthUp];
        if (g_recorded_count != 0) {
            fprintf(stderr, "Post-touch 150ms synthetic mouse suppression failed\n");
            return 1;
        }

        // Once outside the 150ms window, normal mouse events pass through with touch_id == 0.
        g_last_direct_touch_ended_at -= 0.25;
        clear_recorded_events();
        [tpView mouseDown:synthDown];
        CGEventSourceRef source = gg_get_event_source();
        if (!source || CGEventSourceGetLocalEventsFilterDuringSuppressionState(
                source, kCGEventSuppressionStateRemoteMouseDrag) != kCGEventFilterMaskPermitAllEvents) {
            fprintf(stderr, "A virtual drag should allow local input\n");
            return 1;
        }
        // The virtual release must not consume the real mouse grab. Do not post to the system.
        CGEventRef release = CGEventCreateMouseEvent(source, kCGEventLeftMouseUp, CGPointZero,
                                                     kCGMouseButtonLeft);
        if (!release) return 1;
        CGEventSetIntegerValueField(release, kCGEventSourceUserData, GG_PASS_USER_DATA);
        [tpView mouseUp:[NSEvent eventWithCGEvent:release]];
        CFRelease(release);
        if (g_recorded_count != 1) {
            fprintf(stderr, "Virtual release leaked into the trackpad\n");
            return 1;
        }
        [tpView mouseUp:synthUp];
        if (g_recorded_count != 2 || g_recorded[0].kind != GG_EV_MOUSE_DOWN ||
            g_recorded[1].kind != GG_EV_MOUSE_UP || g_recorded[0].touch_id != 0 ||
            (g_recorded[0].flags & GG_DIRECT_TOUCH) != 0) {
            fprintf(stderr, "Normal mouse path failed to recover after deduplication window\n");
            return 1;
        }

        clear_recorded_events();
        dispatch_async(dispatch_get_main_queue(), ^{
            gg_request_drag_lock_cancel();
        });
        if (!drain_wakeups(1) || g_recorded_count != 1 ||
            g_recorded[0].kind != GG_EV_CANCEL_DRAG_LOCK) {
            fprintf(stderr, "Drag cancellation must wake the event loop without a touch\n");
            return 1;
        }
        return 0;
    }
}
