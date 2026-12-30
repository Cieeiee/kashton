#import <AppKit/AppKit.h>
#include <stdbool.h>

// AppKit does not resize a window when it is sent to the Dock. Observe only
// the main window and keep the user's native minimize behavior when disabled.
void desktop_watch_minimize(void *window, bool (*enabled)(void)) {
    NSWindow *main = (__bridge NSWindow *)window;
    [[NSNotificationCenter defaultCenter]
        addObserverForName:NSWindowDidMiniaturizeNotification
        object:main queue:[NSOperationQueue mainQueue]
        usingBlock:^(NSNotification *note) {
            if (enabled()) {
                NSWindow *w = note.object;
                [w orderOut:nil];
            }
        }];
}
