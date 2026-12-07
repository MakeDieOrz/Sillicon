/*
 * macos_sparkle.m — Runtime NSBundle bridge for Sparkle.framework (SPUStandardUpdaterController).
 *
 * Keeps `sillicon-desktop-shell` free of compile-time Sparkle framework linkage so CLI tools,
 * `--self-test`, and `cargo test` run standalone without AppKit RunLoop deadlocks, while
 * `Sillicon.app` loads `Contents/Frameworks/Sparkle.framework` at runtime when SUPublicEDKey +
 * SUFeedURL are valid.
 */

#include "sillicon_shell.h"

#if defined(__APPLE__)
#import <AppKit/AppKit.h>
#import <Foundation/Foundation.h>
#include <dispatch/dispatch.h>
#include <pthread.h>
#include <string.h>

@protocol SilliconSPUUpdaterProto <NSObject>
@property (nonatomic, readonly) BOOL canCheckForUpdates;
@property (nonatomic) BOOL automaticallyChecksForUpdates;
- (void)checkForUpdatesInBackground;
@end

@protocol SilliconSPUStandardUpdaterControllerProto <NSObject>
@property (nonatomic, readonly) id<SilliconSPUUpdaterProto> updater;
- (instancetype)initWithStartingUpdater:(BOOL)startUpdater
                        updaterDelegate:(id)updaterDelegate
                     userDriverDelegate:(id)userDriverDelegate;
- (void)checkForUpdates:(id)sender;
@end

static pthread_mutex_t g_sparkle_lock = PTHREAD_MUTEX_INITIALIZER;
static id<SilliconSPUStandardUpdaterControllerProto> g_sparkle_controller = nil;
static sillicon_sparkle_status_t g_sparkle_status = {0};

static BOOL sillicon_has_valid_eddsa_key(NSDictionary* info) {
    id raw = info[@"SUPublicEDKey"];
    if (![raw isKindOfClass:[NSString class]]) {
        return NO;
    }
    NSString* trimmed = [(NSString*)raw
        stringByTrimmingCharactersInSet:[NSCharacterSet whitespaceAndNewlineCharacterSet]];
    if (trimmed.length == 0) {
        return NO;
    }
    NSData* decoded = [[NSData alloc] initWithBase64EncodedString:trimmed options:0];
    return decoded != nil && decoded.length == 32;
}

static BOOL sillicon_has_valid_feed_url(NSDictionary* info) {
    id raw = info[@"SUFeedURL"];
    if (![raw isKindOfClass:[NSString class]]) {
        return NO;
    }
    NSString* trimmed = [(NSString*)raw
        stringByTrimmingCharactersInSet:[NSCharacterSet whitespaceAndNewlineCharacterSet]];
    return [trimmed hasPrefix:@"https://"] && trimmed.length > 8;
}

/* Must be called on the main thread; updates cached status under lock. */
static void sillicon_refresh_live_updater_flags_on_main(void) {
    pthread_mutex_lock(&g_sparkle_lock);
    id<SilliconSPUStandardUpdaterControllerProto> ctrl = g_sparkle_controller;
    bool started = g_sparkle_status.updater_started;
    pthread_mutex_unlock(&g_sparkle_lock);

    bool can_check = false;
    bool auto_checks = false;
    if (ctrl) {
        id<SilliconSPUUpdaterProto> updater = ctrl.updater;
        if (updater) {
            can_check = started && (bool)updater.canCheckForUpdates;
            auto_checks = (bool)updater.automaticallyChecksForUpdates;
        }
    }

    pthread_mutex_lock(&g_sparkle_lock);
    g_sparkle_status.can_check_for_updates = can_check;
    g_sparkle_status.automatically_checks = auto_checks;
    pthread_mutex_unlock(&g_sparkle_lock);
}

static int32_t sillicon_sparkle_init_on_main(bool start_updater, bool managed_by_homebrew) {
    pthread_mutex_lock(&g_sparkle_lock);
    BOOL already_init = (g_sparkle_controller != nil);
    pthread_mutex_unlock(&g_sparkle_lock);

    if (already_init) {
        sillicon_refresh_live_updater_flags_on_main();
        return 0;
    }

    NSBundle* mainBundle = [NSBundle mainBundle];
    NSString* bundlePath = mainBundle.bundlePath ?: @"";
    if (![bundlePath hasSuffix:@".app"]) {
        pthread_mutex_lock(&g_sparkle_lock);
        memset(&g_sparkle_status, 0, sizeof(g_sparkle_status));
        g_sparkle_status.managed_by_homebrew = managed_by_homebrew;
        pthread_mutex_unlock(&g_sparkle_lock);
        return 0;
    }

    NSDictionary* info = mainBundle.infoDictionary;
    BOOL eddsaOk = sillicon_has_valid_eddsa_key(info);
    BOOL feedOk = sillicon_has_valid_feed_url(info);

    sillicon_sparkle_status_t next_status = {0};
    next_status.managed_by_homebrew = managed_by_homebrew;
    next_status.eddsa_configured = (bool)eddsaOk;
    next_status.feed_configured = (bool)feedOk;

    NSString* frameworksDir = mainBundle.privateFrameworksPath;
    if (frameworksDir.length == 0) {
        pthread_mutex_lock(&g_sparkle_lock);
        g_sparkle_status = next_status;
        pthread_mutex_unlock(&g_sparkle_lock);
        return 0;
    }
    NSString* fwPath = [frameworksDir stringByAppendingPathComponent:@"Sparkle.framework"];
    if (![[NSFileManager defaultManager] fileExistsAtPath:fwPath]) {
        pthread_mutex_lock(&g_sparkle_lock);
        g_sparkle_status = next_status;
        pthread_mutex_unlock(&g_sparkle_lock);
        return 0;
    }

    NSBundle* fwBundle = [NSBundle bundleWithPath:fwPath];
    NSError* loadErr = nil;
    if (!fwBundle || (!fwBundle.isLoaded && ![fwBundle loadAndReturnError:&loadErr])) {
        if (loadErr) {
            NSLog(@"[Sillicon] Failed to load Sparkle.framework: %@", loadErr.localizedDescription);
        }
        pthread_mutex_lock(&g_sparkle_lock);
        g_sparkle_status = next_status;
        pthread_mutex_unlock(&g_sparkle_lock);
        return -2;
    }

    Class ctrlCls = NSClassFromString(@"SPUStandardUpdaterController");
    if (!ctrlCls) {
        pthread_mutex_lock(&g_sparkle_lock);
        g_sparkle_status = next_status;
        pthread_mutex_unlock(&g_sparkle_lock);
        return -3;
    }

    next_status.framework_loaded = true;
    BOOL effectiveStart = start_updater && !managed_by_homebrew && eddsaOk && feedOk;

    id allocObj = [ctrlCls alloc];
    id<SilliconSPUStandardUpdaterControllerProto> ctrl =
        [(id<SilliconSPUStandardUpdaterControllerProto>)allocObj
            initWithStartingUpdater:effectiveStart
                    updaterDelegate:nil
                 userDriverDelegate:nil];
    if (!ctrl) {
        pthread_mutex_lock(&g_sparkle_lock);
        g_sparkle_status = next_status;
        pthread_mutex_unlock(&g_sparkle_lock);
        return -4;
    }

    next_status.updater_started = (bool)effectiveStart;
    if (!effectiveStart && ctrl.updater.automaticallyChecksForUpdates) {
        ctrl.updater.automaticallyChecksForUpdates = NO;
    }

    pthread_mutex_lock(&g_sparkle_lock);
    g_sparkle_controller = ctrl;
    g_sparkle_status = next_status;
    pthread_mutex_unlock(&g_sparkle_lock);

    sillicon_refresh_live_updater_flags_on_main();
    return 0;
}

int32_t sillicon_sparkle_init(bool start_updater, bool managed_by_homebrew) {
    NSString* bundlePath = [NSBundle mainBundle].bundlePath ?: @"";
    if (![bundlePath hasSuffix:@".app"]) {
        pthread_mutex_lock(&g_sparkle_lock);
        memset(&g_sparkle_status, 0, sizeof(g_sparkle_status));
        g_sparkle_status.managed_by_homebrew = managed_by_homebrew;
        pthread_mutex_unlock(&g_sparkle_lock);
        return 0;
    }

    if (pthread_main_np() != 0) {
        return sillicon_sparkle_init_on_main(start_updater, managed_by_homebrew);
    }

    if (NSApp != nil && [NSApp isRunning]) {
        dispatch_async(dispatch_get_main_queue(), ^{
            (void)sillicon_sparkle_init_on_main(start_updater, managed_by_homebrew);
        });
        return 0;
    }
    return -5;
}

int32_t sillicon_sparkle_get_status(sillicon_sparkle_status_t* out_status) {
    if (!out_status) {
        return -1;
    }
    if (pthread_main_np() != 0) {
        sillicon_refresh_live_updater_flags_on_main();
    }
    pthread_mutex_lock(&g_sparkle_lock);
    *out_status = g_sparkle_status;
    pthread_mutex_unlock(&g_sparkle_lock);
    return 0;
}

static int32_t sillicon_sparkle_check_on_main(void) {
    pthread_mutex_lock(&g_sparkle_lock);
    id<SilliconSPUStandardUpdaterControllerProto> ctrl = g_sparkle_controller;
    bool started = g_sparkle_status.updater_started;
    pthread_mutex_unlock(&g_sparkle_lock);

    if (!ctrl || !started) {
        return -1;
    }
    id<SilliconSPUUpdaterProto> updater = ctrl.updater;
    if (!updater || !updater.canCheckForUpdates) {
        return -2;
    }
    if (NSApp) {
        [NSApp activate];
    }
    [ctrl checkForUpdates:nil];
    sillicon_refresh_live_updater_flags_on_main();
    return 0;
}

int32_t sillicon_sparkle_check_for_updates(void) {
    if (pthread_main_np() != 0) {
        return sillicon_sparkle_check_on_main();
    }
    if (NSApp != nil && [NSApp isRunning]) {
        pthread_mutex_lock(&g_sparkle_lock);
        bool started = (g_sparkle_controller != nil) && g_sparkle_status.updater_started;
        bool can_check = g_sparkle_status.can_check_for_updates;
        pthread_mutex_unlock(&g_sparkle_lock);
        if (!started) {
            return -1;
        }
        if (!can_check) {
            return -2;
        }
        dispatch_async(dispatch_get_main_queue(), ^{
            (void)sillicon_sparkle_check_on_main();
        });
        return 0;
    }
    return -1;
}

static int32_t sillicon_sparkle_set_auto_on_main(bool enabled) {
    pthread_mutex_lock(&g_sparkle_lock);
    id<SilliconSPUStandardUpdaterControllerProto> ctrl = g_sparkle_controller;
    bool started = g_sparkle_status.updater_started;
    pthread_mutex_unlock(&g_sparkle_lock);

    if (!ctrl || !started) {
        return -1;
    }
    id<SilliconSPUUpdaterProto> updater = ctrl.updater;
    if (!updater) {
        return -2;
    }
    updater.automaticallyChecksForUpdates = (BOOL)enabled;
    sillicon_refresh_live_updater_flags_on_main();
    return 0;
}

int32_t sillicon_sparkle_set_auto_checks(bool enabled) {
    if (pthread_main_np() != 0) {
        return sillicon_sparkle_set_auto_on_main(enabled);
    }
    if (NSApp != nil && [NSApp isRunning]) {
        pthread_mutex_lock(&g_sparkle_lock);
        bool started = (g_sparkle_controller != nil) && g_sparkle_status.updater_started;
        pthread_mutex_unlock(&g_sparkle_lock);
        if (!started) {
            return -1;
        }
        dispatch_async(dispatch_get_main_queue(), ^{
            (void)sillicon_sparkle_set_auto_on_main(enabled);
        });
        return 0;
    }
    return -1;
}

#endif /* __APPLE__ */
