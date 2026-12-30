#import <AppKit/AppKit.h>
#include <stdbool.h>

bool desktop_bind_status_menu(const void *status, void *menu) {
    NSStatusItem *item = (__bridge NSStatusItem *)status;
    NSStatusBarButton *button = item.button;
    if (!button || !menu) return false;

    // tray-icon adds a mouse event view that temporarily installs its own menu,
    // simulates a click and then clears item.menu. Let the original click reach
    // the system button instead. Leave AppKit's own subviews and action intact.
    Class overlay = NSClassFromString(@"TaoTrayTarget");
    for (NSView *view in button.subviews.copy) {
        if (overlay && [view isKindOfClass:overlay]) {
            [view removeFromSuperview];
        }
    }

    // AppKit tracks the revealed menu bar on the active display and Space,
    // including when another app is full screen. Rebind on every tray redraw.
    item.menu = (__bridge NSMenu *)menu;
    return item.menu == (__bridge NSMenu *)menu;
}
