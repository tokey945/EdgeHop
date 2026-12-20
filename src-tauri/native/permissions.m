#import <AppKit/AppKit.h>
#import <ApplicationServices/ApplicationServices.h>
#include <stdbool.h>

static bool usesPicker(void) {
  return [NSProcessInfo.processInfo isOperatingSystemAtLeastVersion:
          (NSOperatingSystemVersion){27, 3, 0}];
}

int km_permission_state(void) {
  return (CGPreflightPostEventAccess() ? 1 : 0) |
         (CGPreflightListenEventAccess() ? 2 : 0) |
         (usesPicker() ? 4 : 0) |
         (NSProcessInfo.processInfo.operatingSystemVersion.majorVersion >= 27 ? 8 : 0);
}

// Only export the running bundle, never a path supplied by web content.
@interface EHAppIcon : NSImageView <NSDraggingSource>
@end
@implementation EHAppIcon
- (BOOL)acceptsFirstMouse:(NSEvent *)event { return YES; }
- (void)mouseDown:(NSEvent *)event {}
- (void)mouseDragged:(NSEvent *)event {
  NSDraggingItem *item = [[NSDraggingItem alloc]
      initWithPasteboardWriter:NSBundle.mainBundle.bundleURL];
  [item setDraggingFrame:self.bounds contents:self.image];
  [self beginDraggingSessionWithItems:@[item] event:event source:self];
}
- (NSDragOperation)draggingSession:(NSDraggingSession *)session
    sourceOperationMaskForDraggingContext:(NSDraggingContext)context {
  return NSDragOperationCopy | NSDragOperationGeneric | NSDragOperationLink;
}
- (void)reveal:(id)sender {
  [NSWorkspace.sharedWorkspace activateFileViewerSelectingURLs:@[NSBundle.mainBundle.bundleURL]];
}
- (void)copyPath:(NSButton *)sender {
  NSPasteboard *board = NSPasteboard.generalPasteboard;
  [board clearContents];
  sender.title = [board setString:NSBundle.mainBundle.bundlePath forType:NSPasteboardTypeString]
      ? @"已复制路径" : @"重试复制路径";
}
- (void)resetCursorRects {
  [self addCursorRect:self.bounds cursor:NSCursor.openHandCursor];
}
@end

static bool showGuide(bool input) {
  static NSPanel *panel;
  static NSTimer *watch;
  static NSTextField *label;
  static NSButton *copyButton;
  NSURL *bundle = NSBundle.mainBundle.bundleURL;
  if (![bundle.pathExtension.lowercaseString isEqualToString:@"app"]) return false;
  bool picker = usesPicker();
  if (picker) {
    if (input && !CGPreflightListenEventAccess()) CGRequestListenEventAccess();
    if (!input && !CGPreflightPostEventAccess()) CGRequestPostEventAccess();
  }
  NSString *pane = input ? @"Privacy_ListenEvent" : @"Privacy_Accessibility";
  NSString *base = picker ? @"x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?"
                          : @"x-apple.systempreferences:com.apple.preference.security?";
  NSURL *url = [NSURL URLWithString:[base stringByAppendingString:pane]];
  if (![NSWorkspace.sharedWorkspace openURL:url]) return false;
  if (!panel) {
    panel = [[NSPanel alloc] initWithContentRect:NSMakeRect(0,0,288,264)
        styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable |
                  NSWindowStyleMaskUtilityWindow | NSWindowStyleMaskNonactivatingPanel
        backing:NSBackingStoreBuffered defer:NO];
    panel.releasedWhenClosed = NO;
    panel.hidesOnDeactivate = NO;
    panel.floatingPanel = YES;
    panel.collectionBehavior = NSWindowCollectionBehaviorMoveToActiveSpace |
                               NSWindowCollectionBehaviorFullScreenAuxiliary;
    EHAppIcon *icon = [[EHAppIcon alloc] initWithFrame:NSMakeRect(114,194,60,60)];
    icon.image = [NSWorkspace.sharedWorkspace iconForFile:bundle.path];
    icon.imageScaling = NSImageScaleProportionallyUpOrDown;
    icon.toolTip = picker ? @"可拖入「选取App」文件选择窗口" : @"拖动 EdgeHop.app 到系统权限列表";
    [panel.contentView addSubview:icon];
    label = [NSTextField wrappingLabelWithString:@""];
    label.alignment = NSTextAlignmentCenter;
    label.frame = NSMakeRect(14,60,260,128);
    [panel.contentView addSubview:label];
    NSButton *reveal = [NSButton buttonWithTitle:@"在访达中显示" target:icon action:@selector(reveal:)];
    reveal.frame = NSMakeRect(142,16,140,32);
    [panel.contentView addSubview:reveal];
    copyButton = [NSButton buttonWithTitle:@"复制应用路径" target:icon action:@selector(copyPath:)];
    copyButton.frame = NSMakeRect(6,16,136,32);
    [panel.contentView addSubview:copyButton];
  }
  copyButton.title = @"复制应用路径";
  NSString *name = picker ? @"系统与App保护覆盖" :
      (NSProcessInfo.processInfo.operatingSystemVersion.majorVersion >= 27
       ? @"设备控制与数据访问" : @"辅助功能");
  panel.title = input ? @"EdgeHop · 输入监控" : [@"EdgeHop · " stringByAppendingString:name];
  if (picker) {
    NSString *step = input ? @"若未列出，点「+」添加。" :
        @"点「+」，在「最近请求」中找 EdgeHop。";
    label.stringValue = [NSString stringWithFormat:
        @"已有 EdgeHop 时，直接检查授权。\n%@\n\n也可打开文件选择窗口，复制应用路径，按 ⇧⌘G 粘贴路径并回车。\n按系统提示确认授权范围。", step];
  } else {
    label.stringValue = @"将上方图标拖入权限列表，\n然后打开 EdgeHop 旁的开关。\n\n也可点「+」，按 ⇧⌘G 粘贴应用路径。";
  }
  if (!panel.visible) {
    NSRect screen = NSScreen.mainScreen.visibleFrame;
    [panel setFrameOrigin:NSMakePoint(NSMinX(screen)+16,NSMidY(screen)-NSHeight(panel.frame)/2)];
  }
  [panel orderFrontRegardless];
  [watch invalidate];
  watch = [NSTimer scheduledTimerWithTimeInterval:1 repeats:YES block:^(NSTimer *timer) {
    if (!panel.visible) {
      [timer invalidate];
    } else if (km_permission_state() & (input ? 2 : 1)) {
      [panel orderOut:nil];
      [timer invalidate];
    }
  }];
  return true;
}

bool km_open_permission(bool input) {
  if (NSThread.isMainThread) return showGuide(input);
  __block bool opened = false;
  dispatch_sync(dispatch_get_main_queue(), ^{ opened = showGuide(input); });
  return opened;
}
