#define WIN32_LEAN_AND_MEAN
#include "input.h"
#include <windows.h>

static const ULONG_PTR marker = 0x4b4d5331;
static HHOOK mouse_hook, key_hook;
int km_permission(int controller) {
  (void)controller;
  return 1;
}
int km_granted(int controller) { return km_permission(controller); }
int km_bounds(int *w, int *h) {
  *w = GetSystemMetrics(SM_CXSCREEN);
  *h = GetSystemMetrics(SM_CYSCREEN);
  return *w > 2 && *h > 2 && GetSystemMetrics(SM_CMONITORS) == 1;
}
int km_position(int *x, int *y) {
  POINT p;
  if (!GetCursorPos(&p))
    return 0;
  *x = p.x;
  *y = p.y;
  return 1;
}
void km_warp(int x, int y) { SetCursorPos(x, y); }

static LRESULT CALLBACK mouse(int n, WPARAM msg, LPARAM param) {
  if (n == HC_ACTION) {
    MSLLHOOKSTRUCT *e = (MSLLHOOKSTRUCT *)param;
    int consumed = 0;
    if (e->flags & LLMHF_INJECTED)
      return CallNextHookEx(NULL, n, msg, param);
    if (msg == WM_MOUSEMOVE) {
      POINT prev;
      if (GetCursorPos(&prev)) {
        int dx = e->pt.x - prev.x, dy = e->pt.y - prev.y;
        consumed = km_event(KM_MOVE, dx, dy);
        if (!consumed && dx && !(GetAsyncKeyState(VK_SHIFT) & 0x8000) &&
            !(GetAsyncKeyState(VK_CONTROL) & 0x8000) &&
            !(GetAsyncKeyState(VK_MENU) & 0x8000) &&
            !(GetAsyncKeyState(VK_LBUTTON) & 0x8000) &&
            !(GetAsyncKeyState(VK_RBUTTON) & 0x8000)) {
          int w = GetSystemMetrics(SM_CXSCREEN),
              h = GetSystemMetrics(SM_CYSCREEN);
          if (h > 1 &&
              ((e->pt.x <= 0 && dx < 0) || (e->pt.x >= w - 1 && dx > 0)))
            km_event(KM_EDGE, dx > 0 ? 1 : -1,
                     (int)(10000LL * e->pt.y / (h - 1)));
        }
      }
    } else if (msg == WM_MOUSEWHEEL || msg == WM_MOUSEHWHEEL) {
      int d = (SHORT)HIWORD(e->mouseData);
      consumed = km_event(KM_WHEEL, msg == WM_MOUSEHWHEEL ? d : 0,
                          msg == WM_MOUSEWHEEL ? d : 0);
    } else {
      int button = 0, down = 0;
      switch (msg) {
      case WM_LBUTTONDOWN:
        down = 1; /* fall through */
      case WM_LBUTTONUP:
        button = 1;
        break;
      case WM_RBUTTONDOWN:
        down = 1; /* fall through */
      case WM_RBUTTONUP:
        button = 2;
        break;
      case WM_MBUTTONDOWN:
        down = 1; /* fall through */
      case WM_MBUTTONUP:
        button = 3;
        break;
      }
      if (button)
        consumed = km_event(KM_BUTTON, button, down);
    }
    if (consumed)
      return 1;
  }
  return CallNextHookEx(NULL, n, msg, param);
}

static LRESULT CALLBACK keyboard(int n, WPARAM msg, LPARAM param) {
  if (n == HC_ACTION) {
    KBDLLHOOKSTRUCT *e = (KBDLLHOOKSTRUCT *)param;
    if (!(e->flags & LLKHF_INJECTED)) {
      int down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
      if (down && e->vkCode == VK_F12 && km_event(KM_ESCAPE, 0, 0))
        return 1;
      if (km_event(KM_KEY,
                   (int)e->scanCode | ((e->flags & LLKHF_EXTENDED) ? 256 : 0),
                   down))
        return 1;
    }
  }
  return CallNextHookEx(NULL, n, msg, param);
}
void km_run(void) {
  mouse_hook = SetWindowsHookExW(WH_MOUSE_LL, mouse, GetModuleHandleW(NULL), 0);
  key_hook =
      SetWindowsHookExW(WH_KEYBOARD_LL, keyboard, GetModuleHandleW(NULL), 0);
  if (!mouse_hook || !key_hook)
    km_event(KM_ERROR, 0, 0);
  else {
    MSG m;
    while (km_alive()) {
      while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) {
        TranslateMessage(&m);
        DispatchMessageW(&m);
      }
      MsgWaitForMultipleObjects(0, NULL, FALSE, 10, QS_ALLINPUT);
    }
  }
  if (key_hook)
    UnhookWindowsHookEx(key_hook);
  if (mouse_hook)
    UnhookWindowsHookEx(mouse_hook);
}
int km_inject(int kind, int a, int b) {
  INPUT in = {0};
  if (kind == KM_KEY) {
    in.type = INPUT_KEYBOARD;
    in.ki.wScan = (WORD)(a & 255);
    in.ki.dwFlags = KEYEVENTF_SCANCODE |
                    ((a & 256) ? KEYEVENTF_EXTENDEDKEY : 0) |
                    (b ? 0 : KEYEVENTF_KEYUP);
    in.ki.dwExtraInfo = marker;
  } else {
    in.type = INPUT_MOUSE;
    in.mi.dwExtraInfo = marker;
    if (kind == KM_BUTTON) {
      static const DWORD flags[3][2] = {
          {MOUSEEVENTF_LEFTUP, MOUSEEVENTF_LEFTDOWN},
          {MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_RIGHTDOWN},
          {MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MIDDLEDOWN}};
      if (a < 1 || a > 3)
        return 0;
      in.mi.dwFlags = flags[a - 1][!!b];
    } else if (kind == KM_WHEEL) {
      in.mi.dwFlags = a ? MOUSEEVENTF_HWHEEL : MOUSEEVENTF_WHEEL;
      in.mi.mouseData = (DWORD)(a ? a : b);
    } else if (kind == KM_MOVE) {
      int w, h;
      if (!km_bounds(&w, &h))
        return 0;
      in.mi.dwFlags = MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE;
      in.mi.dx = (LONG)(((long long)a * 65536 + 32768) / w);
      in.mi.dy = (LONG)(((long long)b * 65536 + 32768) / h);
    } else
      return 0;
  }
  return SendInput(1, &in, sizeof(in)) == 1;
}
