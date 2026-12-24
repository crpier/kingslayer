// Native X11 input into one game on the dedicated audit display. No game test hooks.
#define _DEFAULT_SOURCE
#include <X11/Xlib.h>
#include <X11/keysym.h>
#include <dirent.h>
#include <limits.h>
#include <math.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

static Display *display;
static Window window;
static const char *output;
static unsigned last_frame;
static bool have_frame;
static long long last_capture_ms;

// A rendered frame must see each input state before the next edge arrives.
static struct InputTiming {
    useconds_t press_us, release_us, motion_us;
} input_timing = {70000, 30000, 30000};

static _Noreturn void fail(const char *message) {
    fprintf(stderr, "Native input audit: %s\n", message);
    exit(1);
}

static void path(char *buffer, const char *directory, const char *name) {
    if (snprintf(buffer, PATH_MAX, "%s/%s", directory, name) >= PATH_MAX)
        fail("capture path is too long");
}

static void focus(void) {
    XSetInputFocus(display, window, RevertToParent, CurrentTime);
    XFlush(display);
    usleep(200000);
    Window focused;
    int revert;
    XGetInputFocus(display, &focused, &revert);
    if (focused != window) fail("game did not receive input focus");
}

static long long now_ms(void) {
    struct timespec now;
    if (clock_gettime(CLOCK_MONOTONIC, &now) != 0) fail("cannot read monotonic clock");
    return now.tv_sec * 1000LL + now.tv_nsec / 1000000;
}

static void wait_until(long long deadline) {
    long long remaining;
    while ((remaining = deadline - now_ms()) > 0) usleep(remaining * 1000);
}

static void key_event(KeySym key, bool down) {
    XEvent event = {0};
    event.xkey.time = now_ms() & 0xffffffff;
    event.xkey.type = down ? KeyPress : KeyRelease;
    event.xkey.display = display;
    event.xkey.window = window;
    event.xkey.root = DefaultRootWindow(display);
    event.xkey.keycode = XKeysymToKeycode(display, key);
    event.xkey.same_screen = true;
    if (!event.xkey.keycode ||
        !XSendEvent(display, window, false, down ? KeyPressMask : KeyReleaseMask, &event))
        fail("cannot send key event");
    XFlush(display);
}

static long long key(KeySym key) {
    static KeySym last_key;
    static long long last_release;
    if (key == last_key) wait_until(last_release + input_timing.press_us / 1000);
    const long long pressed_at = now_ms();
    key_event(key, true);
    usleep(input_timing.press_us);
    key_event(key, false);
    last_key = key;
    last_release = now_ms();
    usleep(input_timing.release_us);
    return pressed_at;
}

static void hover(int x, int y) {
    XWarpPointer(display, None, window, 0, 0, 0, 0, x, y);
    // Xwayland cannot reliably warp the physical Wayland pointer. Deliver motion
    // through the game's X11 event loop as well, before the synthetic button press.
    XEvent event = {0};
    event.xmotion.type = MotionNotify;
    event.xmotion.display = display;
    event.xmotion.window = window;
    event.xmotion.root = DefaultRootWindow(display);
    event.xmotion.x = x;
    event.xmotion.y = y;
    event.xmotion.same_screen = true;
    if (!XSendEvent(display, window, false, PointerMotionMask, &event)) fail("cannot send pointer motion");
    XFlush(display);
    usleep(input_timing.motion_us);
}

static void click(int x, int y) {
    hover(x, y);
    XEvent event = {0};
    event.xbutton.time = now_ms() & 0xffffffff;
    event.xbutton.type = ButtonPress;
    event.xbutton.display = display;
    event.xbutton.window = window;
    event.xbutton.root = DefaultRootWindow(display);
    event.xbutton.x = x;
    event.xbutton.y = y;
    event.xbutton.button = Button1;
    event.xbutton.same_screen = true;
    if (!XSendEvent(display, window, false, ButtonPressMask, &event)) fail("cannot send button press");
    XFlush(display);
    usleep(input_timing.press_us);
    event.xbutton.type = ButtonRelease;
    event.xbutton.time = now_ms() & 0xffffffff;
    if (!XSendEvent(display, window, false, ButtonReleaseMask, &event)) fail("cannot send button release");
    XFlush(display);
    usleep(input_timing.release_us);
}

// Mirror the desktop Layout projection. Negate q/r after flipping to hit the same world tile.
static void tile_pointer(int q, int r, void (*point)(int, int)) {
    XWindowAttributes size;
    if (!XGetWindowAttributes(display, window, &size)) fail("cannot measure audit window");
    const double sqrt3 = sqrt(3.);
    double radius = fmax(8., fmin((size.width - 320) / 17., (size.height - 64) / (11. * sqrt3)));
    point(lround(size.width / 2. + 1.5 * q * radius),
          lround(size.height / 2. + sqrt3 * (r + q / 2.) * radius));
}

static void tile(int q, int r) {
    tile_pointer(q, r, click);
}

static bool complete_png(const char *filename) {
    static const unsigned char end[12] = {0, 0, 0, 0, 'I', 'E', 'N', 'D', 0xae, 0x42, 0x60, 0x82};
    unsigned char bytes[12];
    FILE *file = fopen(filename, "rb");
    if (!file) return false;
    bool complete = fseek(file, -12, SEEK_END) == 0 &&
                    fread(bytes, 1, sizeof(bytes), file) == sizeof(bytes) &&
                    memcmp(bytes, end, sizeof(bytes)) == 0;
    fclose(file);
    return complete;
}

static void copy(const char *source, const char *destination) {
    FILE *in = fopen(source, "rb");
    FILE *out = fopen(destination, "wb");
    if (!in || !out) fail("cannot copy capture");
    unsigned char buffer[8192];
    size_t count;
    while ((count = fread(buffer, 1, sizeof(buffer), in)) != 0)
        if (fwrite(buffer, 1, count, out) != count) fail("cannot write capture");
    if (ferror(in) || fclose(out) != 0) fail("capture I/O failed");
    fclose(in);
}

static bool newest_frame(const char *frames, unsigned *newest) {
    DIR *directory = opendir(frames);
    if (!directory) fail("capture directory missing");
    struct dirent *entry;
    bool found = false;
    while ((entry = readdir(directory)) != NULL) {
        unsigned number;
        int end = 0;
        if (sscanf(entry->d_name, "frame-%u.png%n", &number, &end) == 1 &&
            end > 0 && entry->d_name[end] == '\0' && (!found || number > *newest)) {
            *newest = number;
            found = true;
        }
    }
    closedir(directory);
    return found;
}

static long long snapshot(const char *name) {
    char frames[PATH_MAX], source[PATH_MAX], destination[PATH_MAX], filename[80];
    path(frames, output, "frames");
    // Filenames use frame / 3. Let rendering resume after the previous PNG write
    // before pressing F10 again, and never accept an overwritten frame number.
    if (have_frame) wait_until(last_capture_ms + 180);
    unsigned baseline = 0;
    bool has_baseline = newest_frame(frames, &baseline);
    if (has_baseline != have_frame || (have_frame && baseline != last_frame))
        fail("unexpected capture before F10; use a fresh frames directory");
    const long long requested_at = key(XK_F10);
    const long long deadline = now_ms() + 5000;
    do {
        unsigned newest = 0;
        if (newest_frame(frames, &newest) && (!has_baseline || newest > baseline)) {
            snprintf(filename, sizeof(filename), "frame-%04u.png", newest);
            path(source, frames, filename);
            if (complete_png(source)) {
                snprintf(filename, sizeof(filename), "%s.png", name);
                path(destination, output, filename);
                copy(source, destination);
                last_frame = newest;
                have_frame = true;
                last_capture_ms = now_ms();
                return requested_at;
            }
        }
        usleep(20000);
    } while (now_ms() < deadline);
    fprintf(stderr, "While capturing %s (previous frame: %u)\n", name, last_frame);
    fail("F10 did not produce a fresh complete PNG");
}

int main(int argc, char **argv) {
    if (argc != 3 || (strcmp(argv[2], "normal") && strcmp(argv[2], "minimum")))
        fail("usage: native-input-test OUTPUT_DIRECTORY normal|minimum");
    output = argv[1];
    display = XOpenDisplay(NULL);
    if (!display) fail("cannot open dedicated audit display");
    Window root, parent, *children;
    unsigned count;
    if (!XQueryTree(display, DefaultRootWindow(display), &root, &parent, &children, &count))
        fail("cannot query audit windows");
    unsigned matches = 0;
    for (unsigned i = 0; i < count; ++i) {
        char *name = NULL;
        XFetchName(display, children[i], &name);
        if (name && !strcmp(name, "KINGSLAYER")) { window = children[i]; ++matches; }
        if (name) XFree(name);
    }
    XFree(children);
    if (matches != 1) fail("expected exactly one KINGSLAYER window on the audit display");
    if (!strcmp(argv[2], "minimum")) {
        XResizeWindow(display, window, 1000, 640);
        XFlush(display);
        usleep(300000);
    }
    focus(); snapshot("opening");
    key(XK_c); snapshot("cpu-normal");
    key(XK_c); snapshot("cpu-hard");
    // Logical pixels: fixed corner controls and centers relative to each sheet.
    XWindowAttributes size;
    if (!XGetWindowAttributes(display, window, &size)) fail("cannot measure audit window");
    const int guide_x = (size.width - 784) / 2;
    const int guide_y = (size.height - 568) / 2;
    const int menu_x = (size.width - 560) / 2;
    const int menu_y = (size.height - 500) / 2;
    click(165, 42); snapshot("cpu-easy");
    usleep(3800000);
    tile(0, 4); snapshot("selected");
    tile_pointer(0, 3, hover); snapshot("hover-preview");
    tile(0, 3); snapshot("hover-committed");
    usleep(1300000);
    // The landed pawn stays selected. Start two pawns and a knight, then
    // freeze before those short trips can finish during F10 readback.
    tile(0, 2); tile(1, 3); tile(1, 2); tile(-3, 5); tile(-5, 5);
    key(XK_p); snapshot("three-plays"); key(XK_p);
    usleep(1300000); snapshot("released");
    // The knight stays selected at (-5,5). An unmarked click while it is
    // flying its second leg must neither replace it nor queue a follow-up.
    tile(-4, 3); tile(-5, 1); snapshot("committed");
    key(XK_m); key(XK_Return); focus(); usleep(3800000);

    // The longer local orders leave room for slower input on software renderers.
    input_timing = (struct InputTiming){110000, 70000, 60000};

    // Clear the Black queen's lane, then move its pawn again to open (0,-3).
    key(XK_Right); key(XK_space); key(XK_comma); key(XK_space); // (1,-4) -> (0,-3)
    tile(3, 1); tile(2, 1); // Clear the White bishop's lane in the meantime.
    usleep(1300000);
    // The pawn stays selected on landing; Space here would deselect it.
    key(XK_Down); key(XK_space); // (0,-3) -> (0,-2)
    key(XK_Up); key(XK_Left); key(XK_space); key(XK_Right); key(XK_space); // (-1,-3) -> (0,-3)

    // Prepare the queen and preselect White's first piece before starting the overlap.
    key(XK_period); key(XK_Up); key(XK_space); // Black queen at (1,-5)
    for (int step = 0; step < 6; ++step) key(XK_Down); // Aim at (1,1).
    tile(3, 2); // White bishop
    const long long queen_at = key(XK_space); // 7.2s; still in flight at black-bishop-landed.
    key(XK_Up); key(XK_Up); key(XK_Left);
    key(XK_Up); key(XK_Up); key(XK_Left); key(XK_Up);
    key(XK_space); key(XK_Down); key(XK_Down); // Aim the Black bishop from (-1,-4) at (-1,-2).
    tile(3, 0); // White bishop, 2.4s
    tile(0, 4); tile(0, 3); // White pawn, 1.2s
    const long long bishop_at = key(XK_space); // Black bishop, 2.4s
    const long long paused_at = key(XK_p); // Freeze all four before PNG readback.
    hover(20, 20);
    snapshot("four-plays"); snapshot("paused-before");
    usleep(1000000); snapshot("paused-after");
    const long long resumed_at = key(XK_p);

    // Try the idle knight (-2,-3) -> (-2,-1) while the queen and bishop
    // are spending all six of Black's power.
    key(XK_Left); key(XK_Up); key(XK_space);
    key(XK_Down); key(XK_Down); key(XK_space);
    const long long blocked_at = snapshot("black-third-blocked");
    // Allow 400ms beyond the bishop's nominal landing. The queen has about
    // 1.6s left then, so Black has exactly enough power for the idle knight.
    const long long pause_ms = resumed_at - paused_at;
    wait_until(bishop_at + pause_ms + 2800);
    const long long freed_at = snapshot("black-bishop-landed");
    printf("Local input dispatch: queen to bishop %lld ms, bishop to pause %lld ms; "
           "resume to blocked capture %lld ms; at freed capture, unpaused ages "
           "queen %lld ms, bishop %lld ms.\n",
           bishop_at - queen_at, paused_at - bishop_at, blocked_at - resumed_at,
           freed_at - queen_at - pause_ms, freed_at - bishop_at - pause_ms);
    key(XK_period); key(XK_Right); // Return to the pawn at (0,-2) for flipped play.
    key(XK_h); snapshot("rules");
    click(guide_x + 251, guide_y + 109);
    snapshot("movement");
    key(XK_Escape); snapshot("rules-closed"); key(XK_f); snapshot("flipped");
    // The dialog left the knight selected; Space on the pawn selects it instead.
    usleep(1300000); key(XK_space); key(XK_Up); key(XK_space);
    // The center pawn is still selected; use a different White pawn to test both clicks.
    tile(-1, -3); tile(-1, -2); snapshot("flipped-orders");
    key_event(XK_Shift_L, true); usleep(150000); key(XK_r);
    key_event(XK_Shift_L, false); key(XK_Return);
    usleep(850000); // Wait for the result panel to settle before OCR.
    snapshot("black-resigned");

    // The guide tabs and Back affordance work by mouse on a terminal board, too.
    key(XK_h); click(guide_x + 407, guide_y + 109); snapshot("shortcuts");
    click(guide_x + 705, guide_y + 48); snapshot("shortcuts-closed");
    click(size.width - 54, 42); snapshot("local-match-menu");
    click(menu_x + 143, menu_y + 133); snapshot("switch-to-solo");
    click((size.width - 538) / 2 + 418, (size.height - 299) / 2 + 258);
    // Mode reset retains the flip. After countdown the White king is still blocked.
    usleep(3800000);
    tile(0, -5); snapshot("blocked");
    click(size.width - 54, 42); snapshot("match-menu");
    click(menu_x + 492, menu_y + 200); snapshot("promotion-knight");
    click(menu_x + 477, menu_y + 44); snapshot("promotion-applied");

    key_event(XK_q, true); usleep(250000); XCloseDisplay(display);
    puts("Native controls complete; verify the captured HUD before claiming success.");
    return 0;
}
