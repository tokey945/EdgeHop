#pragma once
/* Wire key codes: PC set 1 scan code; bit 8 denotes E0. Buttons: 1/2/3 =
   left/right/middle. All native callbacks run on a dedicated hook thread.
   Return 1 to suppress local dispatch. */
enum { KM_MOVE = 1, KM_KEY, KM_BUTTON, KM_WHEEL, KM_EDGE, KM_ESCAPE, KM_ERROR };
int km_event(int kind, int a, int b);
int km_alive(void);
void km_run(void);
int km_permission(int controller);
int km_granted(int controller);
int km_bounds(int *width, int *height);
int km_position(int *x, int *y);
void km_warp(int x, int y);
int km_inject(int kind, int a, int b);
