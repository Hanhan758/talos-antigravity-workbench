#import <Cocoa/Cocoa.h>

static BOOL verifyGoogleAntigravitySignature(NSString *appPath) {
  NSString *requirement =
      @"-R=anchor apple generic and identifier \"com.google.antigravity\" and certificate leaf[subject.OU] = \"EQHXZ8M8AV\"";
  NSTask *task = [[NSTask alloc] init];
  task.executableURL = [NSURL fileURLWithPath:@"/usr/bin/codesign"];
  task.arguments = @[@"--verify", @"--strict", requirement, appPath];
  task.standardOutput = [NSPipe pipe];
  task.standardError = [NSPipe pipe];
  if (![task launchAndReturnError:nil]) return NO;
  [task waitUntilExit];
  return task.terminationStatus == 0;
}

static void showAlert(NSString *title, NSString *info) {
  [NSApplication sharedApplication];
  NSAlert *alert = [[NSAlert alloc] init];
  alert.alertStyle = NSAlertStyleWarning;
  alert.messageText = title;
  alert.informativeText = info;
  [alert addButtonWithTitle:@"好"];
  [alert runModal];
}

int main(int argc, const char *argv[]) {
  @autoreleasepool {
    NSProcessInfo *proc = [NSProcessInfo processInfo];
    NSBundle *mainBundle = [NSBundle mainBundle];
    NSString *envApp = proc.environment[@"ANTIGRAVITY_APP_PATH"];
    NSString *plistApp = [mainBundle objectForInfoDictionaryKey:@"AGWAppPath"];
    NSString *appPath = (envApp.length > 0) ? envApp
        : ([plistApp isKindOfClass:[NSString class]] && plistApp.length > 0 ? plistApp : @"/Applications/Antigravity.app");
    NSFileManager *fm = [NSFileManager defaultManager];

    if (![fm fileExistsAtPath:appPath]) {
      showAlert(@"未找到原版 Antigravity",
                [NSString stringWithFormat:@"请先安装 Google Antigravity（未找到：%@）。", appPath]);
      return 1;
    }

    if (!verifyGoogleAntigravitySignature(appPath)) {
      showAlert(@"原版 Antigravity 官方签名校验未通过",
                @"目标应用未通过 Google LLC (EQHXZ8M8AV) / com.google.antigravity 严格签名校验。为保障安全，启动器已停止启动。");
      return 1;
    }

    NSArray<NSRunningApplication *> *running =
        [NSRunningApplication runningApplicationsWithBundleIdentifier:@"com.google.antigravity"];
    if (running.count > 0) {
      [running.firstObject activateWithOptions:NSApplicationActivateIgnoringOtherApps];
      return 0;
    }

    NSString *plistRuntime = [mainBundle objectForInfoDictionaryKey:@"AGWRuntimeDir"];
    NSString *runtimeDir = proc.environment[@"TALOS_AGW_RUNTIME"];
    if (runtimeDir.length == 0) {
      runtimeDir = ([plistRuntime isKindOfClass:[NSString class]] && plistRuntime.length > 0)
          ? plistRuntime
          : [NSHomeDirectory() stringByAppendingPathComponent:@"Library/Application Support/talos-antigravity-workbench/runtime"];
    }
    NSString *binaryPath = [runtimeDir stringByAppendingPathComponent:@"talos-agw"];
    if (![fm isExecutableFileAtPath:binaryPath]) {
      showAlert(@"启动器文件不完整", @"缺少 Rust 运行时 talos-agw，请重新运行 install.sh 安装。");
      return 1;
    }

    NSTask *launcher = [[NSTask alloc] init];
    launcher.executableURL = [NSURL fileURLWithPath:binaryPath];
    launcher.arguments = @[@"run", @"--app", appPath, @"--runtime", runtimeDir];
    launcher.currentDirectoryURL = [NSURL fileURLWithPath:NSHomeDirectory()];
    NSError *err = nil;
    if (![launcher launchAndReturnError:&err]) {
      showAlert(@"启动失败", err.localizedDescription ?: @"无法启动工作台运行时。");
      return 1;
    }
    return 0;
  }
}
