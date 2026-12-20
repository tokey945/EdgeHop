#import <Foundation/Foundation.h>

// Keep a confirmed, interactive session responsive when the window is hidden.
// Do not prevent the display or the computer from sleeping.
void *km_begin_session_activity(void) {
  @autoreleasepool {
    id token = [NSProcessInfo.processInfo
        beginActivityWithOptions:NSActivityUserInitiatedAllowingIdleSystemSleep
                          reason:@"EdgeHop keyboard and pointer sharing"];
    return (__bridge_retained void *)token;
  }
}

void km_end_session_activity(void *token) {
  @autoreleasepool {
    id activity = (__bridge_transfer id)token;
    if (activity) [NSProcessInfo.processInfo endActivity:activity];
  }
}
