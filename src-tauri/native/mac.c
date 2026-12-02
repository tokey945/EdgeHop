#include "input.h"
#include <ApplicationServices/ApplicationServices.h>
#include <math.h>
#include <stdlib.h>
#include <time.h>

static CFMachPortRef tap;
static const int64_t marker = 0x4b4d5331;
/* Apple virtual key -> PC scan set 1; E0 prefix is represented by 0x100. */
static const int pc[128] = {
    [0] = 30,      [1] = 31,      [2] = 32,      [3] = 33,      [4] = 35,
    [5] = 34,      [6] = 44,      [7] = 45,      [8] = 46,      [9] = 47,
    [10] = 86,     [11] = 48,     [12] = 16,     [13] = 17,     [14] = 18,
    [15] = 19,     [16] = 21,     [17] = 20,     [18] = 2,      [19] = 3,
    [20] = 4,      [21] = 5,      [22] = 7,      [23] = 6,      [24] = 13,
    [25] = 10,     [26] = 8,      [27] = 12,     [28] = 9,      [29] = 11,
    [30] = 27,     [31] = 24,     [32] = 22,     [33] = 26,     [34] = 23,
    [35] = 25,     [36] = 28,     [37] = 38,     [38] = 36,     [39] = 40,
    [40] = 37,     [41] = 39,     [42] = 43,     [43] = 51,     [44] = 53,
    [45] = 49,     [46] = 50,     [47] = 52,     [48] = 15,     [49] = 57,
    [50] = 41,     [51] = 14,     [53] = 1,      [54] = 0x15c,  [55] = 0x15b,
    [56] = 42,     [57] = 58,     [58] = 56,     [59] = 29,     [60] = 54,
    [61] = 0x138,  [62] = 0x11d,  [65] = 83,     [67] = 55,     [69] = 78,
    [71] = 69,     [75] = 0x135,  [76] = 0x11c,  [78] = 74,     [82] = 82,
    [83] = 79,     [84] = 80,     [85] = 81,     [86] = 75,     [87] = 76,
    [88] = 77,     [89] = 71,     [91] = 72,     [92] = 73,     [96] = 63,
    [97] = 64,     [98] = 65,     [99] = 61,     [100] = 66,    [101] = 67,
    [103] = 87,    [109] = 68,    [111] = 88,    [115] = 0x147, [116] = 0x149,
    [117] = 0x153, [118] = 62,    [119] = 0x14f, [120] = 60,    [121] = 0x151,
    [122] = 59,    [123] = 0x14b, [124] = 0x14d, [125] = 0x150, [126] = 0x148};
int km_granted(int controller) {
  return CGPreflightPostEventAccess() &&
         (!controller || CGPreflightListenEventAccess());
}
int km_permission(int controller) {
  if (!CGPreflightPostEventAccess()) {
    CGRequestPostEventAccess();
    if (!CGPreflightPostEventAccess())
      return 0;
  }
  if (controller && !CGPreflightListenEventAccess()) {
    CGRequestListenEventAccess();
    return CGPreflightListenEventAccess();
  }
  return 1;
}
// Logical points per millimetre. Diagonals also work for rotated displays.
static double density(CGDirectDisplayID id) {
  CGSize mm = CGDisplayScreenSize(id);
  CGSize points = CGDisplayBounds(id).size;
  if (mm.width <= 0 || mm.height <= 0) return 0;
  return hypot(points.width, points.height) / hypot(mm.width, mm.height);
}
int km_screens(void *context, KmAddScreen add) {
  uint32_t count = 0, actual = 0;
  if (CGGetActiveDisplayList(0, NULL, &count) != kCGErrorSuccess || !count)
    return 0;
  CGDirectDisplayID *ids = calloc(count, sizeof(*ids));
  if (!ids) return 0;
  CGError status = CGGetActiveDisplayList(count, ids, &actual);
  if (status == kCGErrorSuccess) {
    CGDirectDisplayID reference = CGMainDisplayID();
    for (uint32_t i = 0; i < actual; ++i)
      if (CGDisplayIsBuiltin(ids[i])) { reference = ids[i]; break; }
    double baseline = density(reference);
    for (uint32_t i = 0; i < actual; ++i) {
      double gain = baseline > 0 ? density(ids[i]) / baseline : 1;
      if (!isfinite(gain) || gain < 0.2 || gain > 5) gain = 1;
      CGRect r = CGDisplayBounds(ids[i]);
      add(context, (KmRect){(int)CGRectGetMinX(r), (int)CGRectGetMinY(r),
                            (int)CGRectGetMaxX(r), (int)CGRectGetMaxY(r), (int)lround(gain * 1000000)});
    }
  }
  free(ids);
  return status == kCGErrorSuccess && actual > 0;
}
int km_position(int *x, int *y) {
  CGEventRef e = CGEventCreate(NULL);
  if (!e)
    return 0;
  CGPoint p = CGEventGetLocation(e);
  CFRelease(e);
  *x = (int)p.x;
  *y = (int)p.y;
  return 1;
}
void km_warp(int x, int y) { CGWarpMouseCursorPosition(CGPointMake(x, y)); }
int km_associate_cursor(int connected) {
  return (int)CGAssociateMouseAndMouseCursorPosition(connected != 0);
}
static CGEventRef capture(CGEventTapProxy proxy, CGEventType t, CGEventRef e,
                          void *ctx) {
  (void)proxy;
  (void)ctx;
  if (t == kCGEventTapDisabledByTimeout ||
      t == kCGEventTapDisabledByUserInput) {
    km_event(KM_ERROR, 0, 0);
    return e;
  }
  if (CGEventGetIntegerValueField(e, kCGEventSourceUserData) == marker)
    return e;
  int consume = 0;
  if (t == kCGEventKeyDown || t == kCGEventKeyUp || t == kCGEventFlagsChanged) {
    unsigned k =
        (unsigned)CGEventGetIntegerValueField(e, kCGKeyboardEventKeycode);
    int down = t == kCGEventFlagsChanged
                   ? CGEventSourceKeyState(kCGEventSourceStateHIDSystemState,
                                           (CGKeyCode)k)
                   : t == kCGEventKeyDown;
    CGEventFlags flags = CGEventGetFlags(e);
    if (k == 53 && down && ((flags & kCGEventFlagMaskSecondaryFn) ||
        ((flags & kCGEventFlagMaskControl) && (flags & kCGEventFlagMaskAlternate))) &&
        km_event(KM_ESCAPE, 0, 0))
      return NULL;
    if (k < 128 && pc[k])
      consume = km_event(KM_KEY, pc[k], down);
  } else if (t == kCGEventScrollWheel) {
    int v = (int)CGEventGetIntegerValueField(e, kCGScrollWheelEventDeltaAxis1);
    int h = (int)CGEventGetIntegerValueField(e, kCGScrollWheelEventDeltaAxis2);
    consume = km_event(KM_WHEEL, -h * 120, v * 120);
  } else if (t == kCGEventMouseMoved || t == kCGEventLeftMouseDragged ||
             t == kCGEventRightMouseDragged || t == kCGEventOtherMouseDragged) {
    int dx = (int)CGEventGetIntegerValueField(e, kCGMouseEventDeltaX);
    int dy = (int)CGEventGetIntegerValueField(e, kCGMouseEventDeltaY);
    consume = km_event(KM_MOVE, dx, dy);
    if (!consume && dx &&
        !(CGEventGetFlags(e) &
          (kCGEventFlagMaskShift | kCGEventFlagMaskControl |
           kCGEventFlagMaskAlternate | kCGEventFlagMaskCommand))) {
      CGPoint p = CGEventGetLocation(e);
      // Retina locations can be fractional; round toward the outgoing edge.
      int x = dx > 0 ? (int)ceil(p.x) : (int)floor(p.x);
      km_boundary(dx > 0 ? 1 : -1, x, (int)floor(p.y));
    }
  } else {
    int button =
        (int)CGEventGetIntegerValueField(e, kCGMouseEventButtonNumber) + 1;
    if (button >= 1 && button <= 5)
      consume =
          km_event(KM_BUTTON, button,
                   t == kCGEventLeftMouseDown || t == kCGEventRightMouseDown ||
                       t == kCGEventOtherMouseDown);
  }
  return consume ? NULL : e;
}
void km_run(void) {
  CGEventMask mask = 0;
  int types[] = {kCGEventKeyDown,           kCGEventKeyUp,
                 kCGEventFlagsChanged,      kCGEventScrollWheel,
                 kCGEventMouseMoved,        kCGEventLeftMouseDragged,
                 kCGEventRightMouseDragged, kCGEventOtherMouseDragged,
                 kCGEventLeftMouseDown,     kCGEventLeftMouseUp,
                 kCGEventRightMouseDown,    kCGEventRightMouseUp,
                 kCGEventOtherMouseDown,    kCGEventOtherMouseUp};
  for (unsigned i = 0; i < sizeof(types) / sizeof(types[0]); i++)
    mask |= CGEventMaskBit(types[i]);
  tap = CGEventTapCreate(kCGSessionEventTap, kCGHeadInsertEventTap,
                         kCGEventTapOptionDefault, mask, capture, NULL);
  if (!tap) {
    km_event(KM_ERROR, 0, 0);
    return;
  }
  CFRunLoopSourceRef s = CFMachPortCreateRunLoopSource(NULL, tap, 0);
  if (!s) { CFRelease(tap); km_event(KM_ERROR, 0, 0); return; }
  CFRunLoopAddSource(CFRunLoopGetCurrent(), s, kCFRunLoopCommonModes);
  CGEventTapEnable(tap, true);
  while (km_alive())
    CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.02, true);
  CFRunLoopRemoveSource(CFRunLoopGetCurrent(), s, kCFRunLoopCommonModes);
  CFMachPortInvalidate(tap);
  CFRelease(s);
  CFRelease(tap);
}
static int buttons[5], clicks[5], clickx[5], clicky[5], keys[128];
static struct timespec last[5];
static CGEventFlags modifiers(void) {
  CGEventFlags f = 0;
  if (keys[55] || keys[54])
    f |= kCGEventFlagMaskCommand;
  if (keys[56] || keys[60])
    f |= kCGEventFlagMaskShift;
  if (keys[58] || keys[61])
    f |= kCGEventFlagMaskAlternate;
  if (keys[59] || keys[62])
    f |= kCGEventFlagMaskControl;
  return f;
}
int km_inject(int kind, int a, int b) {
  // Injection runs on the session worker. Preserve local hardware events
  // immediately after the final remote move, including when Mac is receiving.
  static CGEventSourceRef source;
  if (!source) {
    source = CGEventSourceCreate(kCGEventSourceStatePrivate);
    if (!source)
      return 0;
    CGEventSourceSetLocalEventsSuppressionInterval(source, 0);
  }
  CGEventRef e = NULL;
  if (kind == KM_KEY) {
    int k = 0;
    while (k < 128 && pc[k] != a)
      k++;
    if (k == 128 || !a)
      return 1; /* unsupported physical key */
    keys[k] = b;
    e = CGEventCreateKeyboardEvent(source, (CGKeyCode)k, b);
  } else if (kind == KM_WHEEL) {
    e = CGEventCreateScrollWheelEvent(source, kCGScrollEventUnitPixel, 2,
                                      (int)round(b / 3.0),
                                      (int)round(-a / 3.0));
  } else if (kind == KM_BUTTON || kind == KM_MOVE) {
    int x = a, y = b, i = 0;
    CGEventType t = kCGEventMouseMoved;
    if (kind == KM_BUTTON) {
      if (a < 1 || a > 5 || !km_position(&x, &y))
        return 0;
      i = a - 1;
      buttons[i] = b;
      const CGEventType types[][2] = {
          {kCGEventLeftMouseUp, kCGEventLeftMouseDown},
          {kCGEventRightMouseUp, kCGEventRightMouseDown},
          {kCGEventOtherMouseUp, kCGEventOtherMouseDown}};
      t = types[i < 2 ? i : 2][!!b];
      if (b) {
        struct timespec now;
        clock_gettime(CLOCK_MONOTONIC, &now);
        double elapsed =
            now.tv_sec - last[i].tv_sec + (now.tv_nsec - last[i].tv_nsec) / 1e9;
        clicks[i] =
            (elapsed < 0.5 && abs(x - clickx[i]) < 5 && abs(y - clicky[i]) < 5)
                ? clicks[i] + 1
                : 1;
        last[i] = now;
        clickx[i] = x;
        clicky[i] = y;
      }
    } else if (buttons[0])
      t = kCGEventLeftMouseDragged;
    else if (buttons[1]) {
      t = kCGEventRightMouseDragged;
      i = 1;
    } else {
      for (int j = 2; j < 5; ++j) {
        if (buttons[j]) { t = kCGEventOtherMouseDragged; i = j; break; }
      }
    }
    e = CGEventCreateMouseEvent(source, t, CGPointMake(x, y), (CGMouseButton)i);
    if (e && kind == KM_BUTTON)
      CGEventSetIntegerValueField(e, kCGMouseEventClickState, clicks[i]);
  }
  if (!e)
    return 0;
  CGEventSetFlags(e, modifiers());
  CGEventSetIntegerValueField(e, kCGEventSourceUserData, marker);
  CGEventPost(kCGHIDEventTap, e);
  CFRelease(e);
  return 1;
}
