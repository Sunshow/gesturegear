// Exercise the real AppKit queue on the main thread, without posting mouse
// events, displaying a window, or granting the test Accessibility permissions.
#import "../src/macos_bridge.m"

static uint32_t received;

void gg_rust_push_macos_event(GgMacRawEvent ev) {
    if (ev.flags & GG_DIRECT_TOUCH) received = ev.kind;
}

void gg_rust_request_stop(void) {}

// One simulated finger. AppKit supplies the touch and its containing event.
@interface TestContact : NSObject
@property NSTouchPhase phase;
@end

@implementation TestContact
- (NSTouchType)type { return NSTouchTypeDirect; }
- (NSNumber *)identity { return @1; }
- (NSPoint)locationInView:(NSView *)view { return NSMakePoint(30, 30); }
- (NSSet *)touchesMatchingPhase:(NSTouchPhase)phase inView:(NSView *)view {
    return (phase & self.phase) ? [NSSet setWithObject:self] : [NSSet set];
}
@end

int main(void) {
    @autoreleasepool {
        [NSApplication sharedApplication];
        [NSApp setActivationPolicy:NSApplicationActivationPolicyProhibited];

        // Exercise native window compositing without showing or activating a panel.
        GGPanel *panel = [[GGPanel alloc] initWithContentRect:NSMakeRect(0, 0, 68, 68)
                                                   styleMask:NSWindowStyleMaskBorderless |
                                                             NSWindowStyleMaskNonactivatingPanel
                                                     backing:NSBackingStoreBuffered
                                                       defer:NO];
        panel.opaque = NO;
        panel.ignoresMouseEvents = NO;
        for (NSNumber *value in @[@0.6, @0.2, @1.0]) {
            gg_macos_window_set_opacity((__bridge void *)panel, value.doubleValue);
            if (fabs(panel.alphaValue - value.doubleValue) > 0.001 ||
                panel.ignoresMouseEvents || panel.canBecomeKeyWindow || panel.visible) {
                fprintf(stderr, "Unexpected panel opacity or input behavior\n");
                return 1;
            }
        }

        // Verify Carbon SecureEventInput linkage and C-level pasteboard firewall under secure input.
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

        GGView *view = [[GGView alloc] initWithFrame:NSMakeRect(0, 0, 68, 68)];
        GGDirectTouch *recognizer = [[GGDirectTouch alloc] initWithTarget:nil action:nil];
        recognizer.allowedTouchTypes = NSTouchTypeMaskDirect;
        [view addGestureRecognizer:recognizer];

        const uint32_t expected[] = {GG_EV_MOUSE_DOWN, GG_EV_MOUSE_DRAGGED, GG_EV_MOUSE_UP,
                                     GG_EV_MOUSE_DOWN, GG_EV_TOUCH_CANCEL};
        for (size_t i = 0; i < sizeof(expected) / sizeof(expected[0]); ++i) {
            uint32_t kind = expected[i];
            received = 0;
            TestContact *contact = [TestContact new];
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
            // Only the bridge may wake this wait. A later mouse event must not
            // accidentally turn a missing wakeup into a passing test.
            NSEvent *wake = [NSApp nextEventMatchingMask:NSEventMaskApplicationDefined
                                               untilDate:[NSDate dateWithTimeIntervalSinceNow:2]
                                                  inMode:NSDefaultRunLoopMode dequeue:YES];
            if (!wake || received != kind) {
                fprintf(stderr, "Missing direct touch or wakeup for kind %u\n", kind);
                return 1;
            }
        }
        return 0;
    }
}
