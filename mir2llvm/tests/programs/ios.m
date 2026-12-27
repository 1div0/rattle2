// iOS cannot spawn programs. Each caller is a separate image exporting just its main.
#import <UIKit/UIKit.h>
#include <dlfcn.h>
#include <unistd.h>

@interface Runner : UIResponder <UIApplicationDelegate, UIWindowSceneDelegate>
@end

@implementation Runner
- (UISceneConfiguration *)application:(UIApplication *)application
    configurationForConnectingSceneSession:(UISceneSession *)session options:(UISceneConnectionOptions *)options {
  UISceneConfiguration *scene = [[UISceneConfiguration alloc] initWithName:nil sessionRole:session.role];
  scene.delegateClass = Runner.class;
  return scene;
}

- (BOOL)application:(UIApplication *)application didFinishLaunchingWithOptions:(NSDictionary *)options {
  // Leave the main thread to UIKit while the arithmetic and thread tests run.
  NSThread *worker = [[NSThread alloc] initWithBlock:^{
    NSBundle *app = NSBundle.mainBundle;
    NSString *list = [NSString stringWithContentsOfFile:[app pathForResource:@"programs" ofType:@"txt"]
                                              encoding:NSUTF8StringEncoding error:NULL];
    if (!list || getpagesize() != 16384) exit(1);
    [list enumerateLinesUsingBlock:^(NSString *name, BOOL *stop) {
      NSString *file = [app.privateFrameworksPath stringByAppendingPathComponent:[name stringByAppendingPathExtension:@"dylib"]];
      printf("running %s\n", name.UTF8String);
      void *image = dlopen(file.fileSystemRepresentation, RTLD_NOW | RTLD_LOCAL | RTLD_FIRST);
      int (*test)(void) = image ? dlsym(image, "main") : NULL;
      if (!test) {
        fprintf(stderr, "%s: %s\n", name.UTF8String, dlerror());
        exit(1);
      }
      // Keep the images loaded. The runtime watchdog can outlive its main.
      int code = test();
      printf("\n= %s %d\n", name.UTF8String, code);
    }];
    exit(0);
  }];
  // runtime.c tests a stack frame larger than the default for secondary threads.
  worker.stackSize = NSThread.mainThread.stackSize;
  [worker start];
  return YES;
}
@end

int main(int argc, char **argv) {
  setbuf(stdout, NULL);
  @autoreleasepool {
    return UIApplicationMain(argc, argv, nil, NSStringFromClass(Runner.class));
  }
}
