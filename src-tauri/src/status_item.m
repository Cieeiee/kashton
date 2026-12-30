#import <AppKit/AppKit.h>
#import <objc/runtime.h>

@interface KashtonStatusMenu : NSObject
@property(nonatomic, strong) NSMenu *menu;
@end

@implementation KashtonStatusMenu
- (void)openMenu:(NSStatusBarButton *)button {
    // Attaching the popup to a window can bring its Space forward. Anchor
    // the menu in screen coordinates without activating the application.
    NSRect frame = [button.window convertRectToScreen:[button convertRect:button.bounds toView:nil]];
    NSPoint anchor = NSMakePoint(NSMinX(frame), NSMinY(frame));
    [button highlight:YES];
    [self.menu popUpMenuPositioningItem:nil atLocation:anchor inView:nil];
    [button highlight:NO];
}
@end

void desktop_bind_status_menu(const void *status, void *menu) {
    NSStatusItem *item = (__bridge NSStatusItem *)status;
    NSStatusBarButton *button = item.button;
    if (!button || !menu) return;

    // The button's target is weak. Keep one target per status item across
    // menu rebuilds so a redraw only replaces the menu, never the handler.
    static char targetKey;
    KashtonStatusMenu *target = objc_getAssociatedObject(item, &targetKey);
    if (!target) {
        target = [KashtonStatusMenu new];
        objc_setAssociatedObject(item, &targetKey, target, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
        item.menu = nil;
        button.target = target;
        button.action = @selector(openMenu:);
        [button sendActionOn:NSEventMaskLeftMouseDown | NSEventMaskRightMouseDown];

        // Let AppKit deliver the original click instead of tray-icon's performClick:.
        for (NSView *view in button.subviews) {
            if ([view isKindOfClass:NSClassFromString(@"TaoTrayTarget")]) {
                view.hidden = YES;
            }
        }
    }
    target.menu = (__bridge NSMenu *)menu;
}
