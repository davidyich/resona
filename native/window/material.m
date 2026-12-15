#import <AppKit/AppKit.h>
#import <objc/runtime.h>

// Keep AppKit's material behind the web view and inside the rounded CSS islands.
// The gap between them and the shadow margins must remain transparent.
void resona_material(uintptr_t handle, int slot, double x, double y,
                     double width, double height, double radius, double opacity) {
    if (![NSThread isMainThread] || !handle || slot < 0 || slot > 15) return;
    NSView *host = (__bridge NSView *)(void *)handle;
    static char keys[16];
    NSVisualEffectView *view = objc_getAssociatedObject(host, &keys[slot]);
    if (width <= 0 || height <= 0) {
        [view removeFromSuperview];
        objc_setAssociatedObject(host, &keys[slot], nil, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
        return;
    }

    if (!view) {
        view = [[NSVisualEffectView alloc] initWithFrame:NSZeroRect];
        view.blendingMode = NSVisualEffectBlendingModeBehindWindow;
        view.material = NSVisualEffectMaterialUnderWindowBackground;
        view.state = NSVisualEffectStateActive;
        [host addSubview:view positioned:NSWindowBelow relativeTo:nil];
        objc_setAssociatedObject(host, &keys[slot], view, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    }
    NSRect rect = NSMakeRect(x, host.isFlipped ? y : NSHeight(host.bounds) - y - height, width, height);
    view.alphaValue = opacity;
    NSRect frame = NSInsetRect(rect, 0.5, 0.5);
    // Geometry reports for moving menus also include the stationary recorder.
    // Reuse its mask when only the position or opacity has changed.
    static char maskRadius;
    BOOL resize = !NSEqualSizes(view.frame.size, frame.size);
    view.frame = frame;
    NSNumber *previous = objc_getAssociatedObject(view, &maskRadius);
    if (!resize && view.maskImage && previous.doubleValue == radius) return;
    objc_setAssociatedObject(view, &maskRadius, @(radius), OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    view.maskImage = [NSImage imageWithSize:view.bounds.size flipped:NO drawingHandler:^BOOL(NSRect area) {
        [NSColor.blackColor setFill];
        [[NSBezierPath bezierPathWithRoundedRect:area xRadius:radius yRadius:radius] fill];
        return YES;
    }];
}
