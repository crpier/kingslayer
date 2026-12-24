// Optional Linux host for the same Blood display list used by web/chess3.js.
#define _POSIX_C_SOURCE 200809L
#include "chess.h"
#include <X11/keysym.h>
#include <cairo-ft.h>
#include <cairo-xlib.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

static cairo_surface_t *scenery, *atlas, *buttons, *smoke;
static cairo_font_face_t *fonts[3];
static const double pi = 3.141592653589793;

static void image(cairo_t *cr, cairo_surface_t *src, double x, double y,
                  double w, double h, double sx, double sy, double sw, double sh) {
    cairo_save(cr);
    cairo_rectangle(cr, x, y, w, h);
    cairo_clip(cr);
    cairo_translate(cr, x, y);
    cairo_scale(cr, w / sw, h / sh);
    cairo_set_source_surface(cr, src, -sx, -sy);
    cairo_pattern_set_filter(cairo_get_source(cr), CAIRO_FILTER_GOOD);
    cairo_paint(cr);
    cairo_restore(cr);
}

static cairo_surface_t *background(const chess_Canvas *canvas) {
    if (!canvas->count || canvas->items[0].op != 8) return scenery;
    enum { W = 896, H = 504, N = W * H };
    static uint32_t pixels[N * 2];
    static double previous = -1;
    if (!smoke) {
        cairo_surface_t *src = cairo_image_surface_create_for_data((unsigned char *)pixels, CAIRO_FORMAT_RGB24, W, H, 4*W);
        cairo_t *cr = cairo_create(src);
        image(cr, scenery, 0, 0, W, H, 0, 0, cairo_image_surface_get_width(scenery), cairo_image_surface_get_height(scenery));
        cairo_destroy(cr);
        cairo_surface_destroy(src);
        smoke = cairo_image_surface_create_for_data((unsigned char *)(pixels + N), CAIRO_FORMAT_RGB24, W, H, 4*W);
    }
    double seconds = canvas->items[0].size;
    if (seconds != previous) {
        cairo_surface_flush(smoke);
        ui_flow(pixels, 2*N, W, H, seconds, 0);
        cairo_surface_mark_dirty(smoke);
        previous = seconds;
    }
    return smoke;
}

static void paint(cairo_t *cr, int width, int height, const chess_Canvas *canvas) {
    cairo_surface_t *art = background(canvas);
    double aspect = (double)width / height;
    double iw = cairo_image_surface_get_width(art), ih = cairo_image_surface_get_height(art);
    double sw = fmin(iw, ih * aspect * 1.15), sh = fmin(ih, iw / aspect * 1.15);
    image(cr, art, 0, 0, width, height, (iw-sw)/2, (ih-sh)/2, sw, sh);
    cairo_set_line_join(cr, CAIRO_LINE_JOIN_ROUND);
    for (unsigned i = 0; i < canvas->count; i++) {
        const chess_Draw *d = &canvas->items[i];
        unsigned rgb = d->color;
        double x = d->x, y = d->y, w = d->w, h = d->h, r = d->size;
        cairo_set_source_rgb(cr, (rgb >> 16) / 255., ((rgb >> 8) & 255) / 255., (rgb & 255) / 255.);
        cairo_new_path(cr);
        switch (d->op) {
        case 1:
            cairo_arc(cr, x+w-r, y+r, r, -pi/2, 0);
            cairo_arc(cr, x+w-r, y+h-r, r, 0, pi/2);
            cairo_arc(cr, x+r, y+h-r, r, pi/2, pi);
            cairo_arc(cr, x+r, y+r, r, pi, 1.5*pi);
            cairo_close_path(cr);
            cairo_fill(cr);
            continue;
        case 2:
            for (int j = 0; j < 6; j++)
                cairo_line_to(cr, x + w*cos(pi*j/3), y + w*sin(pi*j/3));
            cairo_close_path(cr);
            break;
        case 3:
            cairo_arc(cr, x, y, w, 0, 2*pi);
            break;
        case 20:
            if (r < 1) {
                cairo_save(cr);
                double edge = x + w*r*1.1;
                cairo_move_to(cr, x, y);
                cairo_line_to(cr, edge, y);
                cairo_line_to(cr, edge - w*.09, y + h*.39);
                cairo_line_to(cr, edge, y + h*.32);
                cairo_line_to(cr, edge - w*.10, y + h*.70);
                cairo_line_to(cr, edge - w*.03, y + h*.62);
                cairo_line_to(cr, edge - w*.09, y + h);
                cairo_line_to(cr, x, y + h);
                cairo_clip(cr);
            }
            image(cr, buttons, x, y, w, h, rgb%3 * 256, rgb/3 * 128, rgb%3 == 2 ? 512 : 256, 128);
            if (r < 1) cairo_restore(cr);
            continue;
        case 21: {
            cairo_save(cr);
            cairo_translate(cr, x, y);
            cairo_rotate(cr, h);
            if (d->count) {
                double edge = d->count == 1 ? -w/2 : w/2;
                cairo_move_to(cr, -w/2, edge);
                cairo_line_to(cr, -w/2, w*.286);
                cairo_line_to(cr, w/2, -w*.286);
                cairo_line_to(cr, w/2, edge);
                cairo_clip(cr);
            }
            cairo_rectangle(cr, -w/2, -w/2, w, w);
            cairo_clip(cr);
            cairo_scale(cr, w/256, w/256);
            cairo_set_source_surface(cr, atlas, -128 - (int)(rgb%6)*256, -128 - (int)(rgb/6)*256);
            cairo_paint_with_alpha(cr, r);
            cairo_restore(cr);
            continue;
        }
        case 4:
            image(cr, atlas, x-w/2, y-w/2, w, w, rgb%6 * 256, rgb/6 * 256, 256, 256);
            continue;
        case 5: case 6:
            cairo_move_to(cr, x, y);
            cairo_line_to(cr, w, h);
            if (d->op == 6) {
                double gap = hypot(w-x, h-y) / 5;
                if (gap > 0) cairo_set_dash(cr, (double[]){gap*.65, gap*.35}, 2, -gap*.175);
            }
            break;
        case 7: {
            double red = (rgb >> 16) / 255., green = ((rgb >> 8) & 255) / 255., blue = (rgb & 255) / 255.;
            cairo_pattern_t *glow = cairo_pattern_create_radial(x, y, 0, x, y, w);
            cairo_pattern_add_color_stop_rgba(glow, 0, red, green, blue, r);
            cairo_pattern_add_color_stop_rgba(glow, 1, red, green, blue, 0);
            cairo_set_source(cr, glow);
            cairo_rectangle(cr, x-w, y-w, 2*w, 2*w);
            cairo_fill(cr);
            cairo_pattern_destroy(glow);
            continue;
        }
        case 8: continue;
        case 9:
            cairo_set_source_rgba(cr, (rgb >> 16) / 255., ((rgb >> 8) & 255) / 255., (rgb & 255) / 255., r);
            cairo_rectangle(cr, x, y, w, h);
            cairo_fill(cr);
            continue;
        case 19: {
            double length = hypot(w-x, h-y);
            if (!length) continue;
            double dx = (y-h)*r/(2*length), dy = (w-x)*r/(2*length);
            cairo_move_to(cr, x+dx, y+dy);
            cairo_line_to(cr, x-dx, y-dy);
            cairo_line_to(cr, w, h);
            cairo_fill(cr);
            continue;
        }
        default: {
            char text[sizeof d->text + 1] = {0};
            memcpy(text, d->text, d->count);
            cairo_save(cr);
            cairo_set_font_face(cr, fonts[d->op >= 16 ? 2 : d->op >= 13]);
            cairo_set_font_size(cr, r);
            cairo_text_extents_t ext;
            cairo_text_extents(cr, text, &ext);
            cairo_translate(cr, x, y);
            if (ext.x_advance > w && w > 0) cairo_scale(cr, w / ext.x_advance, 1);
            cairo_move_to(cr, -ext.x_advance * ((d->op - 10) % 3) / 2, r * .34);
            cairo_show_text(cr, text);
            cairo_restore(cr);
            continue;
        }
        }
        if (r > 0) {
            cairo_set_line_width(cr, r);
            cairo_stroke(cr);
            if (d->op == 6) cairo_set_dash(cr, NULL, 0, 0);
        } else cairo_fill(cr);
    }
}

static int keycode(KeySym k) {
    if (k >= XK_a && k <= XK_z) return k - XK_a + 'A';
    if (k >= XK_1 && k <= XK_4) return k;
    switch (k) {
    case XK_space: return 32;
    case XK_BackSpace: return 8;
    case XK_Escape: return 27;
    case XK_Return: return 13;
    case XK_comma: return 188;
    case XK_period: return 190;
    case XK_Left: return 37;
    case XK_Up: return 38;
    case XK_Right: return 39;
    case XK_Down: return 40;
    default: return 0;
    }
}

static long long millis(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec * 1000LL + t.tv_nsec / 1000000;
}

int main(int argc, char **argv) {
    Display *display = XOpenDisplay(NULL);
    if (!display) { fputs("An X11 or Xwayland display is required.\n", stderr); return 1; }
    FT_Library library;
    FT_Face faces[3];
    scenery = cairo_image_surface_create_from_png("assets/kingslayer/scenery.png");
    atlas = cairo_image_surface_create_from_png("assets/kingslayer/pieces.png");
    buttons = cairo_image_surface_create_from_png("assets/kingslayer/buttons.png");
    if (cairo_surface_status(scenery) || cairo_surface_status(atlas) || cairo_surface_status(buttons) || FT_Init_FreeType(&library)
        || FT_New_Face(library, "assets/fonts/AdwaitaSans-Regular.ttf", 0, &faces[0])
        || FT_New_Face(library, "assets/fonts/LiberationSerif-Bold.ttf", 0, &faces[1])
        || FT_New_Face(library, "assets/fonts/IBMPlexMono-Medium.ttf", 0, &faces[2])) {
        fputs("Cannot load assets. Run the game from the project root.\n", stderr);
        return 1;
    }
    for (int i = 0; i < 3; i++) fonts[i] = cairo_ft_font_face_create_for_ft_face(faces[i], 0);
    int w = 1280, h = 900, focused = 0, shift = 0, repaint = 1, capture = 0;
    unsigned number = 0;
    const char *dir = argc >= 3 && !strcmp(argv[1], "--capture-dir") ? argv[2] : NULL;
    Window win = XCreateSimpleWindow(display, DefaultRootWindow(display), 0, 0, w, h, 0, 0, 0);
    XStoreName(display, win, "KINGSLAYER");
    XSelectInput(display, win, ExposureMask | StructureNotifyMask | KeyPressMask | KeyReleaseMask |
        ButtonPressMask | PointerMotionMask | LeaveWindowMask | FocusChangeMask);
    Atom close = XInternAtom(display, "WM_DELETE_WINDOW", False);
    XSetWMProtocols(display, win, &close, 1);
    XMapWindow(display, win);
    cairo_surface_t *screen = cairo_xlib_surface_create(display, win, DefaultVisual(display, DefaultScreen(display)), w, h);
    cairo_surface_t *back = NULL;
    static chess_Game g;
    static chess_Log log;
    static chess_Table table;
    static chess_Canvas frame, previous;
    double data[14];
    ui_reset(&table, 0, 0);
    table.native = 1;
    ui_reduce_motion(&table, getenv("KINGSLAYER_REDUCED_MOTION") != NULL);
    new_game(&g);
    long long last = millis();
    for (;;) {
        long long start = millis();
        ui_frame(&table, &g, &log, w, h, 0, focused, 0, fmin(100, start - last));
        last = start;
        while (XPending(display)) {
            XEvent e;
            XNextEvent(display, &e);
            switch (e.type) {
            case ClientMessage: if ((Atom)e.xclient.data.l[0] == close) goto done; break;
            case Expose: repaint = 1; break;
            case ConfigureNotify:
                w = e.xconfigure.width; h = e.xconfigure.height;
                cairo_xlib_surface_set_size(screen, w, h);
                repaint = 1;
                break;
            case FocusIn: case FocusOut:
                focused = e.type == FocusIn;
                shift = 0;
                break;
            case KeyPress: case KeyRelease: {
                KeySym k = XLookupKeysym(&e.xkey, 0);
                if (k == XK_Shift_L || k == XK_Shift_R) shift = e.type == KeyPress;
                if (!focused || e.type == KeyRelease) break;
                if (k == XK_q) goto done;
                if (k == XK_F10 && dir) capture = 1;
                ui_key(&table, &g, data, 14, keycode(k), shift || (e.xkey.state & ShiftMask));
                break;
            }
            case LeaveNotify:
                ui_pointer(&table, &g, data, 14, 0, 0, 0, -1000, -1000);
                break;
            case MotionNotify:
                ui_pointer(&table, &g, data, 14, 0, 0, 0, e.xmotion.x, e.xmotion.y);
                break;
            case ButtonPress:
                if (focused && (e.xbutton.button == Button1 || e.xbutton.button == Button3))
                    ui_pointer(&table, &g, data, 14, e.xbutton.button == Button1 ? 1 : 2,
                        e.xbutton.x, e.xbutton.y, e.xbutton.x, e.xbutton.y);
                break;
            }
        }
        ui_frame(&table, &g, &log, w, h, 0, focused, 0, 0);
        unsigned count = ui_draw(&frame, &table, &g);
        if (repaint || count != previous.count || memcmp(frame.items, previous.items, count * sizeof(chess_Draw))) {
            if (repaint) {
                if (back) cairo_surface_destroy(back);
                back = cairo_image_surface_create(CAIRO_FORMAT_RGB24, w, h);
                repaint = 0;
            }
            cairo_t *cr = cairo_create(back);
            paint(cr, w, h, &frame);
            cairo_destroy(cr);
            cr = cairo_create(screen);
            cairo_set_source_surface(cr, back, 0, 0);
            cairo_paint(cr);
            cairo_destroy(cr);
            cairo_surface_flush(screen);
            XFlush(display);
            previous = frame;
        }
        if (capture) {
            char path[4096];
            if (snprintf(path, sizeof path, "%s/frame-%04u.png", dir, ++number) >= (int)sizeof path
                || cairo_surface_write_to_png(back, path)) fputs("Could not save frame\n", stderr);
            capture = 0;
        }
        long delay = 16 - (millis() - start);
        if (delay > 0) nanosleep(&(struct timespec){0, delay * 1000000}, NULL);
    }
done:
    if (back) cairo_surface_destroy(back);
    cairo_surface_destroy(screen);
    cairo_surface_destroy(atlas);
    cairo_surface_destroy(buttons);
    cairo_surface_destroy(scenery);
    if (smoke) cairo_surface_destroy(smoke);
    for (int i = 0; i < 3; i++) cairo_font_face_destroy(fonts[i]);
    cairo_debug_reset_static_data();
    for (int i = 0; i < 3; i++) FT_Done_Face(faces[i]);
    FT_Done_FreeType(library);
    XCloseDisplay(display);
    return 0;
}
