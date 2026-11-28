#import <AppKit/AppKit.h>
unsigned long long km_clip_version(void) {
  @autoreleasepool { return (unsigned long long)[NSPasteboard generalPasteboard].changeCount; }
}

#include <stdio.h>
int km_publish_file(const char *from, const char *to) {
  return renamex_np(from, to, RENAME_EXCL);
}
