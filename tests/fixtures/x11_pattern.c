/*
 * Synthetic, local-only X11 test fixture. It must remain connected while
 * xcap records so the X server cannot reset after its last client disconnects.
 * It paints two known opaque rectangles; no desktop/user data is read.
 */
#include <X11/Xlib.h>
#include <stdio.h>
#include <stdlib.h>

int main(void) {
    Display *display = XOpenDisplay(NULL);
    if (!display) {
        fputs("cannot open the dedicated X11 display\n", stderr);
        return EXIT_FAILURE;
    }
    const int screen = DefaultScreen(display);
    const Colormap cmap = DefaultColormap(display, screen);
    XColor left, right;
    if (!XParseColor(display, cmap, "#335577", &left) ||
        !XAllocColor(display, cmap, &left) ||
        !XParseColor(display, cmap, "#996633", &right) ||
        !XAllocColor(display, cmap, &right)) {
        XCloseDisplay(display);
        fputs("could not allocate fixture colors\n", stderr);
        return EXIT_FAILURE;
    }
    /* No window manager is used in the dedicated Xvfb server. Place the
       visible test window at (0, 0) with no border, over the root window. */
    Window window = XCreateSimpleWindow(display, RootWindow(display, screen),
                                        0, 0, 400, 300, 0,
                                        left.pixel, left.pixel);
    XStoreName(display, window, "RustySnip synthetic capture fixture");
    XSelectInput(display, window, ExposureMask | StructureNotifyMask);
    GC gc = XCreateGC(display, window, 0, NULL);
    XMapRaised(display, window);
    XEvent event;
    do {
        XNextEvent(display, &event);
    } while (event.type != MapNotify);

    for (;;) {
        XSetForeground(display, gc, left.pixel);
        XFillRectangle(display, window, gc, 0, 0, 200, 300);
        XSetForeground(display, gc, right.pixel);
        XFillRectangle(display, window, gc, 200, 0, 200, 300);
        XSync(display, False);
        static int ready = 0;
        if (!ready) {
            puts("ready");
            fflush(stdout);
            ready = 1;
        }
        /* Keep the display connection/visible window alive. Repaint on
           expose; the Rust test child guard terminates us on all exits. */
        XNextEvent(display, &event);
    }
}
