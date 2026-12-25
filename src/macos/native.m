#import <AppKit/AppKit.h>
#import <ApplicationServices/ApplicationServices.h>
#import <QuartzCore/QuartzCore.h>
#import <CoreText/CoreText.h>
#import <unistd.h>
#import <libproc.h>
#import <CoreAudio/CoreAudio.h>
#import <AudioToolbox/AudioServices.h>
#import <IOKit/ps/IOPowerSources.h>
#import <ifaddrs.h>
#import <arpa/inet.h>

static id axValue(AXUIElementRef element, CFStringRef key);

static NSString *string(const void *p, size_t n) {
    return [[NSString alloc] initWithBytes:p length:n encoding:NSUTF8StringEncoding] ?: @"";
}
static CGContextRef bitmap(void *pixels, int w, int h) {
    CGColorSpaceRef space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    CGContextRef ctx = CGBitmapContextCreate(pixels, w, h, 8, w * 4, space,
                                             kCGBitmapByteOrder32Little | kCGImageAlphaPremultipliedFirst);
    CGColorSpaceRelease(space);
    return ctx;
}
CGContextRef pal_canvas_scaled(int w, int h, int scale) {
    if (scale < 1)
        scale = 1;
    if (scale > 2)
        scale = 2;
    CGContextRef ctx = bitmap(NULL, w * scale, h * scale);
    if (ctx) {
        CGContextTranslateCTM(ctx, 0, h * scale);
        CGContextScaleCTM(ctx, scale, -scale);
    }
    return ctx;
}
CGContextRef pal_canvas(int w, int h) { return pal_canvas_scaled(w, h, 1); }
void pal_free(CGContextRef c) { CGContextRelease(c); }
void *pal_bytes(CGContextRef c) { return CGBitmapContextGetData(c); }

void pal_shape(CGContextRef c, int kind, float x, float y, float w, float h, float r, float l,
               uint32_t rgba) {
    CGRect rect = CGRectMake(x, y, w, h);
    if (kind == 0) {
        CGContextClearRect(c, rect);
        return;
    }
    if (kind == 7) {
        CGContextSaveGState(c);
        CGContextClipToRect(c, rect);
        return;
    }
    if (kind == 8) {
        CGContextRestoreGState(c);
        return;
    }
    if (kind == 9) {
        CGContextSaveGState(c);
        CGContextTranslateCTM(c, x, y);
        CGContextRotateCTM(c, M_PI_4);
        return;
    }
    CGFloat red = (rgba >> 24) / 255., green = ((rgba >> 16) & 255) / 255., blue = ((rgba >> 8) & 255) / 255.,
            a = (rgba & 255) / 255.;
    CGContextSetRGBFillColor(c, red, green, blue, a);
    CGContextSetRGBStrokeColor(c, red, green, blue, a);
    CGContextSetLineWidth(c, l);
    if (kind == 3 || kind == 4) {
        CGContextSetLineCap(c, kind == 4 ? kCGLineCapRound : kCGLineCapButt);
        CGContextMoveToPoint(c, x, y);
        CGContextAddLineToPoint(c, w, h);
        CGContextStrokePath(c);
    } else if (kind >= 5) {
        CGContextAddEllipseInRect(c, CGRectMake(x - r, y - r, 2 * r, 2 * r));
        CGContextDrawPath(c, kind == 5 ? kCGPathFill : kCGPathStroke);
    } else {
        if (kind == 2)
            rect = CGRectInset(rect, l / 2, l / 2);
        if (CGRectIsEmpty(rect))
            return;
        if (r > 0) {
            r = MIN(r, MIN(rect.size.width, rect.size.height) / 2);
            CGPathRef path = CGPathCreateWithRoundedRect(rect, r, r, NULL);
            CGContextAddPath(c, path);
            CGPathRelease(path);
        } else
            CGContextAddRect(c, rect);
        CGContextDrawPath(c, kind == 1 ? kCGPathFill : kCGPathStroke);
    }
}
void pal_bitmap(CGContextRef c, void *data, uint32_t sw, uint32_t sh, float x, float y, float w, float h,
                float a, bool linear) {
    CGContextRef source = bitmap(data, sw, sh);
    if (!source)
        return;
    CGImageRef image = CGBitmapContextCreateImage(source);
    CGContextSaveGState(c);
    CGContextSetInterpolationQuality(c, linear ? kCGInterpolationLow : kCGInterpolationNone);
    CGContextSetAlpha(c, a);
    CGContextTranslateCTM(c, x, y + h);
    CGContextScaleCTM(c, 1, -1);
    CGContextDrawImage(c, CGRectMake(0, 0, w, h), image);
    CGContextRestoreGState(c);
    CGImageRelease(image);
    CGContextRelease(source);
}
typedef struct {
    float size;
    int weight, align;
    bool center, wrap, mono;
} Format;
void pal_text(CGContextRef c, const void *p, size_t n, const Format *f, float x, float y, float w, float h,
              uint32_t rgba, float *size) {
    @autoreleasepool {
        if (w <= 0 || h <= 0 || n == 0) {
            if (size) {
                size[0] = 0;
                size[1] = 0;
            }
            return;
        }
        CTFontRef font =
            CTFontCreateWithName(f->mono ? (f->weight ? CFSTR("Menlo-Bold") : CFSTR("Menlo-Regular"))
                                         : (f->weight ? CFSTR("HelveticaNeue-Bold") : CFSTR("HelveticaNeue")),
                                 f->size, NULL);
        CTTextAlignment align = f->align == 1   ? kCTTextAlignmentCenter
                                : f->align == 2 ? kCTTextAlignmentRight
                                                : kCTTextAlignmentLeft;
        CTLineBreakMode mode = f->wrap ? kCTLineBreakByWordWrapping : kCTLineBreakByTruncatingTail;
        CTParagraphStyleSetting options[] = {{kCTParagraphStyleSpecifierAlignment, sizeof(align), &align},
                                             {kCTParagraphStyleSpecifierLineBreakMode, sizeof(mode), &mode}};
        CTParagraphStyleRef style = CTParagraphStyleCreate(options, 2);
        CGColorRef fg = CGColorCreateSRGB((rgba >> 24) / 255., ((rgba >> 16) & 255) / 255.,
                                          ((rgba >> 8) & 255) / 255., (rgba & 255) / 255.);
        NSDictionary *attrs = @{
            (__bridge NSString *)kCTFontAttributeName : (__bridge id)font,
            (__bridge NSString *)kCTParagraphStyleAttributeName : (__bridge id)style,
            (__bridge NSString *)kCTForegroundColorAttributeName : (__bridge id)fg
        };
        NSAttributedString *text = [[NSAttributedString alloc] initWithString:string(p, n) attributes:attrs];
        CTFramesetterRef fs = CTFramesetterCreateWithAttributedString((__bridge CFAttributedStringRef)text);
        CGSize fit = CTFramesetterSuggestFrameSizeWithConstraints(fs, CFRangeMake(0, 0), NULL,
                                                                  CGSizeMake(w, CGFLOAT_MAX), NULL);
        if (size) {
            size[0] = ceil(fit.width);
            size[1] = MIN(h, ceil(fit.height));
        } else {
            CGContextSaveGState(c);
            CGContextClipToRect(c, CGRectMake(x, y, w, h));
            if (f->center)
                y += MAX(0, (h - ceil(fit.height)) / 2);
            CGFloat height = MAX(h, ceil(fit.height) + 2);
            CGContextTranslateCTM(c, x, y + height);
            CGContextScaleCTM(c, 1, -1);
            CGContextSetTextMatrix(c, CGAffineTransformIdentity);
            CGPathRef path = CGPathCreateWithRect(CGRectMake(0, 0, w, height), NULL);
            CTFrameRef frame = CTFramesetterCreateFrame(fs, CFRangeMake(0, 0), path, NULL);
            CTFrameDraw(frame, c);
            CFRelease(frame);
            CGPathRelease(path);
            CGContextRestoreGState(c);
        }
        CFRelease(fs);
        CGColorRelease(fg);
        CFRelease(style);
        CFRelease(font);
    }
}
static NSSound *chime;
void pal_sound(const void *p, size_t n) {
    NSData *data = [NSData dataWithBytes:p length:n];
    dispatch_async(dispatch_get_main_queue(), ^{
      [chime stop];
      chime = [[NSSound alloc] initWithData:data];
      [chime play];
    });
}

// The shared engine uses top-left coordinates in logical screen points.
static CGFloat top(void) { return NSMaxY(NSScreen.screens.firstObject.frame); }
static void rect(int *out, NSRect frame) {
    out[0] = NSMinX(frame);
    out[1] = top() - NSMaxY(frame);
    out[2] = NSWidth(frame);
    out[3] = NSHeight(frame);
}
static NSScreen *nearestScreen(int x, int y) {
    NSScreen *best = NSScreen.screens.firstObject;
    double distance = DBL_MAX;
    for (NSScreen *s in NSScreen.screens) {
        NSRect f = s.frame;
        double dx = MAX(0, MAX(NSMinX(f) - x, x - NSMaxX(f)));
        double dy = MAX(0, MAX(NSMinY(f) - (top() - y), (top() - y) - NSMaxY(f)));
        if (dx * dx + dy * dy < distance) {
            best = s;
            distance = dx * dx + dy * dy;
        }
    }
    return best;
}
void pal_screen(int x, int y, int *out) {
    NSScreen *best = nearestScreen(x, y);
    rect(out, best.frame);
    rect(out + 4, best.visibleFrame);
}
int pal_scale_at(int x, int y) {
    NSScreen *best = nearestScreen(x, y);
    return (best && best.backingScaleFactor >= 1.5) ? 2 : 1;
}
void pal_cursor_icon(int kind) {
    NSCursor *c = NSCursor.arrowCursor;
    switch (kind) {
    case 1:
        c = NSCursor.pointingHandCursor;
        break;
    case 2:
        c = NSCursor.IBeamCursor;
        break;
    case 3:
        c = NSCursor.resizeUpDownCursor;
        break;
    case 4:
        c = NSCursor.resizeLeftRightCursor;
        break;
    case 5:
        c = NSCursor.crosshairCursor;
        break;
    case 6:
        c = NSCursor.openHandCursor;
        break;
    case 7:
        c = NSCursor.closedHandCursor;
        break;
    default:
        break;
    }
    [c set];
}
void pal_cursor(int *out) {
    NSPoint pos = NSEvent.mouseLocation;
    out[0] = pos.x;
    out[1] = top() - pos.y;
}
void pal_eat(int x, int y, int dx, uint64_t ms) {
    CGWarpMouseCursorPosition(CGPointMake(x, y));
    CGDisplayHideCursor(kCGDirectMainDisplay);
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, ms * NSEC_PER_MSEC), dispatch_get_main_queue(), ^{
      CGDisplayShowCursor(kCGDirectMainDisplay);
      CGWarpMouseCursorPosition(CGPointMake(x + dx, y));
    });
}
bool pal_dark(void) {
    return [[NSApp.effectiveAppearance
        bestMatchFromAppearancesWithNames:@[ NSAppearanceNameAqua, NSAppearanceNameDarkAqua ]]
        isEqual:NSAppearanceNameDarkAqua];
}
uint64_t pal_idle(void) {
    return 1000 * CGEventSourceSecondsSinceLastEventType(kCGEventSourceStateCombinedSessionState,
                                                         kCGAnyInputEventType);
}
uint32_t pal_count(int type) {
    return CGEventSourceCounterForEventType(kCGEventSourceStateCombinedSessionState, type);
}
bool pal_mic(void) {
    AudioObjectPropertyAddress addr = {kAudioHardwarePropertyDefaultInputDevice,
                                       kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain};
    AudioDeviceID dev = 0;
    UInt32 size = sizeof(dev), running = 0;
    if (AudioObjectGetPropertyData(kAudioObjectSystemObject, &addr, 0, NULL, &size, &dev))
        return false;
    addr.mSelector = kAudioDevicePropertyDeviceIsRunningSomewhere;
    return !AudioObjectGetPropertyData(dev, &addr, 0, NULL, &size, &running) && running;
}
static AudioDeviceID defaultOutputDevice(void) {
    AudioObjectPropertyAddress addr = {kAudioHardwarePropertyDefaultOutputDevice,
                                       kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain};
    AudioDeviceID dev = kAudioObjectUnknown;
    UInt32 size = sizeof(dev);
    if (AudioObjectGetPropertyData(kAudioObjectSystemObject, &addr, 0, NULL, &size, &dev))
        return kAudioObjectUnknown;
    return dev;
}
static bool resolveVolumeAddr(AudioDeviceID dev, AudioObjectPropertyAddress *out) {
    AudioObjectPropertyAddress virt = {kAudioHardwareServiceDeviceProperty_VirtualMainVolume,
                                       kAudioDevicePropertyScopeOutput, kAudioObjectPropertyElementMain};
    if (AudioObjectHasProperty(dev, &virt)) {
        *out = virt;
        return true;
    }
    AudioObjectPropertyAddress ch1 = {kAudioDevicePropertyVolumeScalar,
                                      kAudioDevicePropertyScopeOutput, 1};
    if (AudioObjectHasProperty(dev, &ch1)) {
        *out = ch1;
        return true;
    }
    return false;
}
int pal_volume_get(void) {
    AudioDeviceID dev = defaultOutputDevice();
    if (dev == kAudioObjectUnknown)
        return -1;
    AudioObjectPropertyAddress volAddr;
    if (!resolveVolumeAddr(dev, &volAddr))
        return -1;
    Float32 scalar = 0.0f;
    UInt32 size = sizeof(scalar);
    if (AudioObjectGetPropertyData(dev, &volAddr, 0, NULL, &size, &scalar))
        return -1;
    int pct = (int)lroundf(fminf(fmaxf(scalar, 0.0f), 1.0f) * 100.0f);
    AudioObjectPropertyAddress muteAddr = {kAudioDevicePropertyMute, kAudioDevicePropertyScopeOutput,
                                           kAudioObjectPropertyElementMain};
    UInt32 muted = 0;
    size = sizeof(muted);
    if (AudioObjectHasProperty(dev, &muteAddr))
        AudioObjectGetPropertyData(dev, &muteAddr, 0, NULL, &size, &muted);
    return pct | (muted ? 256 : 0);
}
int pal_volume_set(int level) {
    AudioDeviceID dev = defaultOutputDevice();
    if (dev == kAudioObjectUnknown)
        return -1;
    AudioObjectPropertyAddress volAddr;
    if (!resolveVolumeAddr(dev, &volAddr))
        return -1;
    int clamped = level < 0 ? 0 : (level > 100 ? 100 : level);
    Float32 scalar = (Float32)clamped / 100.0f;
    if (AudioObjectSetPropertyData(dev, &volAddr, 0, NULL, sizeof(scalar), &scalar))
        return -1;
    if (clamped > 0) {
        AudioObjectPropertyAddress muteAddr = {kAudioDevicePropertyMute, kAudioDevicePropertyScopeOutput,
                                               kAudioObjectPropertyElementMain};
        Boolean settable = false;
        if (AudioObjectHasProperty(dev, &muteAddr) &&
            !AudioObjectIsPropertySettable(dev, &muteAddr, &settable) && settable) {
            UInt32 muted = 0;
            AudioObjectSetPropertyData(dev, &muteAddr, 0, NULL, sizeof(muted), &muted);
        }
    }
    int cur = pal_volume_get();
    return cur >= 0 ? cur : clamped;
}
int pal_volume_toggle_mute(void) {
    AudioDeviceID dev = defaultOutputDevice();
    if (dev == kAudioObjectUnknown)
        return -1;
    AudioObjectPropertyAddress muteAddr = {kAudioDevicePropertyMute, kAudioDevicePropertyScopeOutput,
                                           kAudioObjectPropertyElementMain};
    Boolean settable = false;
    if (!AudioObjectHasProperty(dev, &muteAddr) ||
        AudioObjectIsPropertySettable(dev, &muteAddr, &settable) || !settable)
        return -1;
    UInt32 muted = 0;
    UInt32 size = sizeof(muted);
    if (AudioObjectGetPropertyData(dev, &muteAddr, 0, NULL, &size, &muted))
        return -1;
    muted = muted ? 0 : 1;
    if (AudioObjectSetPropertyData(dev, &muteAddr, 0, NULL, sizeof(muted), &muted))
        return -1;
    return pal_volume_get();
}
uint32_t pal_clip_seq(void) {
    @autoreleasepool {
        return (uint32_t)NSPasteboard.generalPasteboard.changeCount;
    }
}
bool pal_copy(const void *p, size_t n) {
    NSPasteboard *pb = NSPasteboard.generalPasteboard;
    [pb clearContents];
    return [pb setString:string(p, n) forType:NSPasteboardTypeString];
}
int pal_power(void) {
    @autoreleasepool {
        CFTypeRef info = IOPSCopyPowerSourcesInfo();
        if (!info)
            return -1;
        NSArray *items = CFBridgingRelease(IOPSCopyPowerSourcesList(info));
        int value = -1;
        for (id item in items) {
            NSDictionary *d =
                (__bridge NSDictionary *)IOPSGetPowerSourceDescription(info, (__bridge CFTypeRef)item);
            int max = [d[@"Max Capacity"] intValue];
            if (max > 0) {
                value = 100 * [d[@"Current Capacity"] intValue] / max;
                if ([d[@"Power Source State"] isEqual:@"AC Power"])
                    value += 256;
                break;
            }
        }
        CFRelease(info);
        return value;
    }
}
char *pal_banners(void);
char *pal_string(int key) {
    if (key == 6)
        return pal_banners();
    @autoreleasepool {
        NSString *s = nil;
        if (key == 5)
            s = NSProcessInfo.processInfo.hostName;
        if (key == 0)
            s = NSWorkspace.sharedWorkspace.frontmostApplication.localizedName;
        if (key == 1)
            s = [NSPasteboard.generalPasteboard stringForType:NSPasteboardTypeString];
        if (key == 2) {
            struct ifaddrs *list = NULL;
            NSMutableArray *ips = [NSMutableArray new];
            if (!getifaddrs(&list)) {
                for (struct ifaddrs *p = list; p; p = p->ifa_next) {
                    if (!p->ifa_addr || p->ifa_addr->sa_family != AF_INET)
                        continue;
                    char buf[INET_ADDRSTRLEN];
                    if (inet_ntop(AF_INET, &((struct sockaddr_in *)p->ifa_addr)->sin_addr, buf, sizeof(buf)))
                        [ips addObject:[NSString stringWithUTF8String:buf]];
                }
                freeifaddrs(list);
            }
            s = [ips componentsJoinedByString:@" "];
        }
        if (key == 3 || key == 7) {
            NSMutableArray *names = [NSMutableArray new];
            for (NSRunningApplication *app in NSWorkspace.sharedWorkspace.runningApplications)
                if (key == 7 && app.bundleIdentifier)
                    [names addObject:app.bundleIdentifier];
                else if (key == 3 && app.localizedName)
                    [names addObject:app.localizedName];
            s = [names componentsJoinedByString:@"\n"];
        }
        if (key == 8)
            s = NSWorkspace.sharedWorkspace.frontmostApplication.bundleIdentifier;
        if (key == 9) {
            NSMutableSet *names = [NSMutableSet new];
            for (NSRunningApplication *app in NSWorkspace.sharedWorkspace.runningApplications)
                if (app.localizedName.length)
                    [names addObject:app.localizedName];
            int count = proc_listallpids(NULL, 0);
            if (count > 0) {
                int cap = count + 64;
                pid_t *pids = calloc((size_t)cap, sizeof(pid_t));
                if (pids) {
                    int got = proc_listallpids(pids, cap * (int)sizeof(pid_t));
                    if (got > cap)
                        got = cap;
                    char buf[256];
                    for (int i = 0; i < got; i++) {
                        if (pids[i] > 0 && proc_name(pids[i], buf, sizeof(buf)) > 0) {
                            NSString *name = [NSString stringWithUTF8String:buf];
                            if (name.length)
                                [names addObject:name];
                        }
                    }
                    free(pids);
                }
            }
            s = [[names allObjects] componentsJoinedByString:@"\n"];
        }
        if (key == 4) {
            pid_t pid = NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier;
            NSArray *windows = CFBridgingRelease(CGWindowListCopyWindowInfo(
                kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements, kCGNullWindowID));
            for (NSDictionary *win in windows) {
                if ([win[@"kCGWindowOwnerPID"] intValue] == pid && [win[@"kCGWindowLayer"] intValue] == 0) {
                    s = win[@"kCGWindowName"];
                    break;
                }
            }
            if (!s.length && pid > 0 && AXIsProcessTrusted()) {
                AXUIElementRef app = AXUIElementCreateApplication(pid);
                if (app) {
                    AXUIElementSetMessagingTimeout(app, 0.1);
                    id focused = axValue(app, kAXFocusedWindowAttribute);
                    if (focused) {
                        id title = axValue((__bridge AXUIElementRef)focused, kAXTitleAttribute);
                        if ([title isKindOfClass:NSString.class])
                            s = title;
                    }
                    CFRelease(app);
                }
            }
        }
        return s ? strdup(s.UTF8String) : NULL;
    }
}
bool pal_trash(const void *p, size_t n) {
    NSURL *url = [NSURL fileURLWithPath:string(p, n)];
    return [NSFileManager.defaultManager trashItemAtURL:url resultingItemURL:NULL error:NULL];
}

#import <IOKit/IOKitLib.h>
#import <mach/mach.h>
#import <net/if.h>
#import <sys/mount.h>
#import <Carbon/Carbon.h>

uint32_t pal_devices(bool audio) {
    if (audio) {
        AudioObjectPropertyAddress addr = {kAudioHardwarePropertyDevices, kAudioObjectPropertyScopeGlobal,
                                           kAudioObjectPropertyElementMain};
        UInt32 size = 0;
        AudioObjectGetPropertyDataSize(kAudioObjectSystemObject, &addr, 0, NULL, &size);
        return size / sizeof(AudioDeviceID);
    }
    uint32_t count = 0;
    io_iterator_t it;
    if (!IOServiceGetMatchingServices(kIOMainPortDefault, IOServiceMatching("IOHIDDevice"), &it)) {
        io_object_t obj;
        while ((obj = IOIteratorNext(it))) {
            count++;
            IOObjectRelease(obj);
        }
        IOObjectRelease(it);
    }
    return count;
}
bool pal_disk(const void *p, size_t n, uint64_t *v) {
    @autoreleasepool {
        struct statfs fs;
        if (statfs(string(p, n).fileSystemRepresentation, &fs))
            return false;
        v[0] = fs.f_bavail * fs.f_bsize;
        v[1] = fs.f_blocks * fs.f_bsize;
        return true;
    }
}
void pal_metrics(uint64_t *v) {
    @autoreleasepool {
        host_cpu_load_info_data_t cpu = {0};
        mach_msg_type_number_t n = HOST_CPU_LOAD_INFO_COUNT;
        mach_port_t host = mach_host_self();
        host_statistics(host, HOST_CPU_LOAD_INFO, (host_info_t)&cpu, &n);
        v[0] = (uint64_t)cpu.cpu_ticks[CPU_STATE_USER] + cpu.cpu_ticks[CPU_STATE_SYSTEM] +
               cpu.cpu_ticks[CPU_STATE_NICE];
        v[1] = v[0] + cpu.cpu_ticks[CPU_STATE_IDLE];
        vm_statistics64_data_t vm = {0};
        n = HOST_VM_INFO64_COUNT;
        host_statistics64(host, HOST_VM_INFO64, (host_info64_t)&vm, &n);
        mach_port_deallocate(mach_task_self(), host);
        v[2] = (uint64_t)vm_page_size * (vm.active_count + vm.wire_count + vm.compressor_page_count);
        v[3] = NSProcessInfo.processInfo.physicalMemory;
        v[6] = NSProcessInfo.processInfo.systemUptime;
        struct ifaddrs *list = NULL;
        if (!getifaddrs(&list)) {
            for (struct ifaddrs *p = list; p; p = p->ifa_next) {
                if (!p->ifa_addr || p->ifa_addr->sa_family != AF_LINK || !p->ifa_data ||
                    (p->ifa_flags & IFF_LOOPBACK))
                    continue;
                struct if_data *d = p->ifa_data;
                v[4] += d->ifi_ibytes;
                v[5] += d->ifi_obytes;
            }
            freeifaddrs(list);
        }
        io_iterator_t it;
        // IOAccelerator exports different counters depending on GPU/driver.
        // Leave dedicated VRAM unavailable for unified-memory GPUs.
        if (!IOServiceGetMatchingServices(kIOMainPortDefault, IOServiceMatching("IOAccelerator"), &it)) {
            io_object_t obj;
            while ((obj = IOIteratorNext(it))) {
                NSDictionary *d = CFBridgingRelease(
                    IORegistryEntryCreateCFProperty(obj, CFSTR("PerformanceStatistics"), NULL, 0));
                NSNumber *util = d[@"Device Utilization %"] ?: d[@"GPU Core Utilization"];
                if (util && util.doubleValue >= 0 && util.doubleValue <= 100) {
                    uint64_t load = 1 + llround(util.doubleValue * 100);
                    if (load > v[9]) {
                        v[9] = load;
                        v[10] = [d[@"vramUsedBytes"] unsignedLongLongValue];
                        v[11] = [d[@"vramFreeBytes"] unsignedLongLongValue];
                    }
                }
                IOObjectRelease(obj);
            }
            IOObjectRelease(it);
        }
        if (!IOServiceGetMatchingServices(kIOMainPortDefault, IOServiceMatching("IOBlockStorageDriver"),
                                          &it)) {
            io_object_t obj;
            while ((obj = IOIteratorNext(it))) {
                NSDictionary *d =
                    CFBridgingRelease(IORegistryEntryCreateCFProperty(obj, CFSTR("Statistics"), NULL, 0));
                v[7] += [d[@"Bytes (Read)"] unsignedLongLongValue];
                v[8] += [d[@"Bytes (Write)"] unsignedLongLongValue];
                IOObjectRelease(obj);
            }
            IOObjectRelease(it);
        }
    }
}
bool pal_fullscreen(void) {
    pid_t pid = NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier;
    if (pid == getpid())
        return false;
    NSArray *windows = CFBridgingRelease(CGWindowListCopyWindowInfo(
        kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements, kCGNullWindowID));
    for (NSDictionary *win in windows) {
        if ([win[@"kCGWindowOwnerPID"] intValue] != pid || [win[@"kCGWindowLayer"] intValue] != 0)
            continue;
        CGRect bounds;
        if (!CGRectMakeWithDictionaryRepresentation((__bridge CFDictionaryRef)win[@"kCGWindowBounds"],
                                                    &bounds))
            continue;
        for (NSScreen *screen in NSScreen.screens) {
            int f[4];
            rect(f, screen.frame);
            if (CGRectContainsRect(bounds, CGRectMake(f[0] + 1, f[1] + 1, f[2] - 2, f[3] - 2)))
                return true;
        }
    }
    return false;
}

extern bool rust_start(void);
extern void rust_event(int, int, float);
extern void rust_files(const char **, size_t);
extern void rust_panel(int, int, float, float, uint32_t, const void *, size_t);
static NSPanel *overlays[4];
static NSWindow *panels[3];
static id closeObservers[3];
static NSStatusItem *statusItem;
// IDs 1001..1023, including the slot menu and nine save/copy pairs.
static EventHotKeyRef keys[23];
@interface PalSlotChoice : NSObject
@property NSInteger selected;
@end
@implementation PalSlotChoice
- (void)pick:(NSMenuItem *)item { self.selected = item.tag; }
@end

int pal_slots(const char *const *labels, int n, uint32_t mask) {
    @autoreleasepool {
        PalSlotChoice *target = [PalSlotChoice new];
        target.selected = -1;
        NSMenu *root = [NSMenu new];
        for (int group = 0; group < 3; group++) {
            NSMenu *menu = root;
            if (group) {
                if (group == 1) [root addItem:NSMenuItem.separatorItem];
                NSString *title = [NSString stringWithUTF8String:labels[3*n+group-1]];
                NSMenuItem *parent = [root addItemWithTitle:title action:nil keyEquivalent:@""];
                menu = [[NSMenu alloc] initWithTitle:title];
                parent.submenu = menu;
            }
            menu.autoenablesItems = NO;
            for (int i = 0; i < n; i++) {
                int index = group*n+i;
                NSString *title = [NSString stringWithUTF8String:labels[index]];
                NSMenuItem *item = [menu addItemWithTitle:title action:@selector(pick:) keyEquivalent:@""];
                item.tag = index;
                if (group == 0) {
                    item.keyEquivalent = [NSString stringWithFormat:@"%d", i+1];
                    item.keyEquivalentModifierMask = 0;
                }
                item.target = target;
                item.enabled = group == 1 || (mask & (1u << i));
            }
        }
        [root popUpMenuPositioningItem:nil atLocation:NSEvent.mouseLocation inView:nil];
        return (int)target.selected;
    }
}
static const uint32_t codes[] = {
    65,  83,  68,  70,  72,  71,  90,  88, 67,  86,  0,   66,  81,  87,  69,  82,  89, 84,  49, 50,  51,  52,
    54,  53,  187, 57,  55,  189, 56,  48, 221, 79,  85,  219, 73,  80,  13,  76,  74, 222, 75, 186, 220, 188,
    191, 78,  77,  190, 9,   32,  192, 8,  0,   27,  0,   0,   0,   0,   0,   0,   0,  0,   0,  0,   128, 110,
    0,   106, 0,   107, 0,   0,   0,   0,  0,   111, 13,  0,   109, 129, 130, 0,   96, 97,  98, 99,  100, 101,
    102, 103, 0,   104, 105, 0,   0,   0,  0,   0,   116, 117, 118, 114, 119, 120, 0,  122, 0,  124, 127, 125,
    0,   121, 0,   123, 0,   126, 45,  36, 33,  46,  115, 35,  113, 34,  112, 37,  39, 40,  38};
bool pal_bind(int id, uint32_t mods, uint32_t vk) {
    int i = id - 1001;
    if (i < 0 || i >= (int)(sizeof(keys) / sizeof(keys[0])))
        return false;
    EventHotKeyRef next = NULL;
    if (vk) {
        size_t k = 0;
        while (k < sizeof(codes) / sizeof(codes[0]) && codes[k] != vk)
            k++;
        if (k == sizeof(codes) / sizeof(codes[0]))
            return false;
        EventHotKeyID hot = {'PPal', (UInt32)id};
        if (RegisterEventHotKey(k, mods, hot, GetApplicationEventTarget(), 0, &next))
            return false;
    }
    if (keys[i])
        UnregisterEventHotKey(keys[i]);
    keys[i] = next;
    return true;
}
static OSStatus shortcut(EventHandlerCallRef handler, EventRef e, void *user) {
    (void)handler;
    (void)user;
    EventHotKeyID key;
    if (GetEventParameter(e, kEventParamDirectObject, typeEventHotKeyID, NULL, sizeof(key), NULL, &key))
        return eventNotHandledErr;
    rust_event(10, key.id, 0);
    return noErr;
}
bool pal_mouse_pressed(void) { return NSEvent.pressedMouseButtons != 0; }
uint32_t pal_mods(void) { return (uint32_t)(NSEvent.modifierFlags >> 16); }
@interface PalView : NSView <NSDraggingDestination>
@property int panel;
@end
@implementation PalView
- (BOOL)isFlipped {
    return YES;
}
- (BOOL)wantsUpdateLayer {
    return YES;
}
- (void)updateLayer {
}
- (BOOL)acceptsFirstResponder {
    return YES;
}
- (BOOL)acceptsFirstMouse:(NSEvent *)e {
    return YES;
}
- (void)pointer:(NSEvent *)e kind:(int)kind {
    NSPoint pos = [self convertPoint:e.locationInWindow fromView:nil];
    if (self.panel >= 0)
        rust_panel(self.panel, kind, pos.x, pos.y, 0, NULL, 0);
    else if (kind == 2 || kind == 3)
        rust_event(kind == 2 ? 1 : 3, 0, 0);
}
- (void)mouseDown:(NSEvent *)e {
    [self pointer:e kind:2];
}
- (void)mouseUp:(NSEvent *)e {
    [self pointer:e kind:3];
}
- (void)mouseMoved:(NSEvent *)e {
    [self pointer:e kind:1];
}
- (void)updateTrackingAreas {
    [super updateTrackingAreas];
    for (NSTrackingArea *area in [self.trackingAreas copy])
        [self removeTrackingArea:area];
    if (self.panel >= 0) {
        NSTrackingAreaOptions opts = NSTrackingMouseEnteredAndExited | NSTrackingMouseMoved |
                                     NSTrackingActiveAlways | NSTrackingInVisibleRect;
        [self addTrackingArea:[[NSTrackingArea alloc] initWithRect:NSZeroRect options:opts owner:self userInfo:nil]];
    }
}
- (void)mouseExited:(NSEvent *)e {
    (void)e;
    if (self.panel >= 0)
        rust_panel(self.panel, 8, 0, 0, 0, NULL, 0);
}
- (void)mouseDragged:(NSEvent *)e {
    if (self.panel < 0)
        rust_event(2, 0, 0);
    else
        [self mouseMoved:e];
}
- (void)rightMouseDown:(NSEvent *)e {
    if (self.panel == 0) {
        NSPoint pos = [self convertPoint:e.locationInWindow fromView:nil];
        rust_panel(self.panel, 7, pos.x, pos.y, 1, NULL, 0);
    }
}
- (void)rightMouseUp:(NSEvent *)e {
    if (self.panel < 0)
        rust_event(4, 0, 0);
    else if (self.panel == 0) {
        NSPoint pos = [self convertPoint:e.locationInWindow fromView:nil];
        rust_panel(self.panel, 7, pos.x, pos.y, 0, NULL, 0);
    } else
        [self.window close];
}
- (void)scrollWheel:(NSEvent *)e {
    float factor = e.hasPreciseScrollingDeltas ? 1 : 42;
    if (self.panel >= 0)
        rust_panel(self.panel, 4, e.scrollingDeltaX * factor, e.scrollingDeltaY * factor, 0, NULL, 0);
    else
        rust_event((e.modifierFlags & (NSEventModifierFlagCommand | NSEventModifierFlagControl)) ? 6 : 5, 0,
                   e.scrollingDeltaY * factor);
}
- (void)key:(NSEvent *)e kind:(int)kind {
    if (self.panel < 0)
        return;
    const char *s = e.characters.UTF8String;
    rust_panel(self.panel, kind, 0, 0, e.keyCode < sizeof(codes) / sizeof(codes[0]) ? codes[e.keyCode] : 0, s,
               s ? strlen(s) : 0);
}
- (void)keyDown:(NSEvent *)e {
    if (self.panel < 0) {
        if (e.keyCode == 53)
            rust_event(9, 0, 0);
        return;
    }
    if (e.keyCode == 12 && (e.modifierFlags & NSEventModifierFlagCommand)) {
        [NSApp terminate:nil];
        return;
    }
    if (e.keyCode == 13 && (e.modifierFlags & NSEventModifierFlagCommand)) {
        [self.window close];
        return;
    }
    [self key:e kind:5];
}
- (void)keyUp:(NSEvent *)e {
    [self key:e kind:6];
}
- (NSDragOperation)draggingEntered:(id<NSDraggingInfo>)sender {
    rust_event(7, 0, 0);
    return NSDragOperationCopy;
}
- (void)draggingExited:(id<NSDraggingInfo>)sender {
    rust_event(8, 0, 0);
}
- (BOOL)performDragOperation:(id<NSDraggingInfo>)sender {
    rust_event(8, 0, 0);
    NSArray *urls =
        [sender.draggingPasteboard readObjectsForClasses:@[ NSURL.class ]
                                                 options:@{NSPasteboardURLReadingFileURLsOnlyKey : @YES}];
    if (!urls.count)
        return NO;
    const char **files = calloc(urls.count, sizeof(char *));
    if (!files)
        return NO;
    for (NSUInteger i = 0; i < urls.count; i++)
        files[i] = [urls[i] fileSystemRepresentation];
    rust_files(files, urls.count);
    free(files);
    return YES;
}
@end
@interface PalOverlay : NSPanel
@end
@implementation PalOverlay
// Allow the transparent pet/HUD/radial canvas above the pet's head to extend past the menu bar,
// matching Windows layered window clamping in pointer.rs.
- (NSRect)constrainFrameRect:(NSRect)frameRect toScreen:(NSScreen *)screen {
    (void)screen;
    return frameRect;
}
@end
@interface PalWindow : NSWindow
@end
@implementation PalWindow
- (BOOL)canBecomeKeyWindow {
    return YES;
}
- (void)resignKeyWindow {
    [super resignKeyWindow];
    if (self == panels[1] || self == panels[2]) {
        dispatch_async(dispatch_get_main_queue(), ^{
            if (!self.keyWindow && self.visible && !self.attachedSheet && !NSApp.modalWindow)
                [self close];
        });
    }
}
@end
static PalView *viewFor(int id) {
    PalView *v = [PalView new];
    v.panel = id;
    v.wantsLayer = YES;
    v.layer.magnificationFilter = @"nearest";
    v.layer.minificationFilter = @"nearest";
    return v;
}
static void display(NSWindow *window, CGContextRef c) {
    CGImageRef image = CGBitmapContextCreateImage(c);
    [CATransaction begin];
    [CATransaction setDisableActions:YES];
    window.contentView.layer.contents = (__bridge id)image;
    [CATransaction commit];
    CGImageRelease(image);
}
void pal_present(CGContextRef canvas, int id, int x, int y, int w, int h, float alpha, bool interactive) {
    if (!canvas) {
        if (overlays[id].visible)
            [overlays[id] orderOut:nil];
        return;
    }
    NSRect frame = NSMakeRect(x, top() - y - h, w, h);
    NSPanel *panel = overlays[id];
    if (!panel) {
        panel = [[PalOverlay alloc]
            initWithContentRect:frame
                      styleMask:NSWindowStyleMaskBorderless | NSWindowStyleMaskNonactivatingPanel
                        backing:NSBackingStoreBuffered
                          defer:NO];
        panel.opaque = NO;
        panel.backgroundColor = NSColor.clearColor;
        panel.hasShadow = NO;
        panel.hidesOnDeactivate = NO;
        panel.level = NSFloatingWindowLevel + id;
        panel.collectionBehavior = NSWindowCollectionBehaviorCanJoinAllSpaces |
                                   NSWindowCollectionBehaviorFullScreenAuxiliary |
                                   NSWindowCollectionBehaviorStationary;
        panel.contentView = viewFor(-1);
        if (id == 0)
            [panel.contentView registerForDraggedTypes:@[ NSPasteboardTypeFileURL ]];
        overlays[id] = panel;
    }
    if (!NSEqualRects(panel.frame, frame))
        [panel setFrame:frame display:NO];
    panel.alphaValue = alpha;
    panel.ignoresMouseEvents = !interactive;
    if (w > 0)
        panel.contentView.layer.contentsScale = (CGFloat)CGBitmapContextGetWidth(canvas) / (CGFloat)w;
    display(panel, canvas);
    if (!panel.visible)
        [panel orderFrontRegardless];
}
void pal_panel_style(int id, bool dark, bool en) {
    NSWindow *panel = panels[id];
    if (!panel)
        return;
    panel.appearance =
        [NSAppearance appearanceNamed:dark ? NSAppearanceNameDarkAqua : NSAppearanceNameAqua];
    if (id == 0)
        panel.title = en ? @"Pixel Pal — Settings" : @"Pixel Pal — Настройки";
}
void pal_panel_frame(int id, void *pixels, size_t w, size_t h) {
    // Snapshot egui's transient buffer before returning to Rust.
    CGContextRef ctx = bitmap(NULL, (int)w, (int)h);
    if (!ctx)
        return;
    memcpy(CGBitmapContextGetData(ctx), pixels, w * h * 4);
    display(panels[id], ctx);
    CGContextRelease(ctx);
}
void pal_panel_close(int id) {
    dispatch_async(dispatch_get_main_queue(), ^{
      [panels[id] close];
    });
}
void pal_panel_open(int id, int x, int y, int w, int h, bool en) {
    if (!panels[id]) {
        NSUInteger style = id ? NSWindowStyleMaskBorderless
                              : NSWindowStyleMaskTitled | NSWindowStyleMaskClosable |
                                    NSWindowStyleMaskMiniaturizable | NSWindowStyleMaskResizable;
        NSWindow *panel = [[PalWindow alloc] initWithContentRect:NSMakeRect(0, 0, w, h)
                                                       styleMask:style
                                                         backing:NSBackingStoreBuffered
                                                           defer:NO];
        panel.releasedWhenClosed = NO;
        panel.acceptsMouseMovedEvents = YES;
        panel.title = en ? @"Pixel Pal — Settings" : @"Pixel Pal — Настройки";
        panel.contentView = viewFor(id);
        [panel makeFirstResponder:panel.contentView];
        if (id) {
            panel.level = NSFloatingWindowLevel + 4;
            panel.backgroundColor = NSColor.clearColor;
            panel.opaque = NO;
        } else {
            panel.contentMinSize = NSMakeSize(680, 480);
            [panel center];
            [panel setFrameAutosaveName:@"PixelPalSettings"];
        }
        panels[id] = panel;
        closeObservers[id] = [[NSNotificationCenter defaultCenter]
            addObserverForName:NSWindowWillCloseNotification
                        object:panel
                         queue:nil
                    usingBlock:^(NSNotification *note) {
                      (void)note;
                      rust_panel(id, 9, 0, 0, 0, NULL, 0);
                      panels[id] = nil;
                      [[NSNotificationCenter defaultCenter] removeObserver:closeObservers[id]];
                      closeObservers[id] = nil;
                    }];
    }
    if (id)
        [panels[id] setFrame:NSMakeRect(x, top() - y - h, w, h) display:NO];
    [NSApp activateIgnoringOtherApps:YES];
    [panels[id] makeKeyAndOrderFront:nil];
}
extern uint32_t rust_interval(void);
static NSTimer *animationTimer;
// A native file dialog may re-enter the AppKit run loop inside egui rendering.
static BOOL renderingPanel;
static void scheduleAnimation(void) {
    double seconds = rust_interval() / 1000.;
    if (animationTimer && animationTimer.timeInterval == seconds)
        return;
    [animationTimer invalidate];
    animationTimer = [NSTimer scheduledTimerWithTimeInterval:seconds
                                                     repeats:YES
                                                       block:^(NSTimer *timer) {
                                                         (void)timer;
                                                         if (renderingPanel) return;
                                                         rust_event(0, 0, 0);
                                                         scheduleAnimation();
                                                       }];
}
@interface PalDelegate : NSObject <NSApplicationDelegate, NSMenuDelegate>
@end
@implementation PalDelegate
- (void)command:(NSMenuItem *)item {
    if (item.tag == 9)
        [NSApp terminate:nil];
    else
        rust_event(10, (int)item.tag, 0);
}
- (void)menuNeedsUpdate:(NSMenu *)menu {
    (void)menu;
    extern void rust_menu(void);
    rust_menu();
}
- (void)applicationDidFinishLaunching:(NSNotification *)n {
    EventTypeSpec spec = {kEventClassKeyboard, kEventHotKeyPressed};
    InstallApplicationEventHandler(shortcut, 1, &spec, NULL, NULL);
    if (!rust_start()) {
        exit(1);
    }
    NSString *trayPath = [NSBundle.mainBundle pathForResource:@"TrayIcon" ofType:@"png"];
    NSImage *icon = trayPath ? [[NSImage alloc] initWithContentsOfFile:trayPath] : nil;
    if (!icon) {
        icon = [[NSBundle.mainBundle imageForResource:@"PixelPal"] copy];
    }
    if (icon) {
        statusItem = [NSStatusBar.systemStatusBar statusItemWithLength:NSSquareStatusItemLength];
        icon.size = NSMakeSize(18, 18);
        statusItem.button.image = icon;
        statusItem.button.imageScaling = NSImageScaleProportionallyDown;
        statusItem.button.toolTip = @"Pixel Pal";
    } else {
        statusItem = [NSStatusBar.systemStatusBar statusItemWithLength:NSVariableStatusItemLength];
        statusItem.button.title = @"Pixel Pal";
    }
    statusItem.autosaveName = @"PixelPalStatusItem";
    statusItem.visible = YES;
    NSMenu *menu = [NSMenu new];
    menu.delegate = self;
    statusItem.menu = menu;
    extern void rust_menu(void);
    rust_menu();
    if ([NSProcessInfo.processInfo.arguments containsObject:@"--smoke-test"]) {
        rust_event(0, 0, 0);
        rust_event(10, 2, 0);
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 2 * NSEC_PER_SEC), dispatch_get_main_queue(), ^{
          fprintf(stderr, "AppKit smoke: pet=%d view=%d settings=%d view=%d tray=%d\n", overlays[0].visible,
                  overlays[0].contentView.layer.contents != nil, panels[0].visible,
                  panels[0].contentView.layer.contents != nil, statusItem.visible && statusItem.button.image != nil);
          if (!overlays[0].visible || !overlays[0].contentView.layer.contents || !panels[0].visible ||
              !panels[0].contentView.layer.contents || !statusItem.visible || !statusItem.button.image)
              exit(2);
          rust_event(10, 12, 0);
          dispatch_after(dispatch_time(DISPATCH_TIME_NOW, NSEC_PER_SEC), dispatch_get_main_queue(), ^{
            if (!panels[0].visible || !panels[1].visible || !panels[1].contentView.layer.contents)
                exit(3);
            fprintf(stderr, "AppKit smoke: separate reminder window displayed alongside settings\n");
            [panels[1] close];
            [panels[0] close];
            [NSApp terminate:nil];
          });
        });
    }
    scheduleAnimation();
    [NSTimer scheduledTimerWithTimeInterval:0.055
                                    repeats:YES
                                      block:^(NSTimer *timer) {
                                        (void)timer;
                                        if (renderingPanel) return;
                                        for (int i = 0; i < 3; i++)
                                            if (panels[i].visible && !panels[i].miniaturized) {
                                                NSSize size = panels[i].contentView.bounds.size;
                                                renderingPanel = YES;
                                                rust_panel(i, 0, size.width, size.height,
                                                           panels[i].backingScaleFactor, NULL, 0);
                                                renderingPanel = NO;
                                            }
                                      }];
}
- (void)applicationWillTerminate:(NSNotification *)n {
    rust_event(11, 0, 0);
}
@end
void pal_menu(int id, const void *p, size_t n, int state) {
    if (!statusItem.menu)
        statusItem.menu = [NSMenu new];
    if (id == 0) {
        [statusItem.menu removeAllItems];
        return;
    }
    if (id == -1) {
        [statusItem.menu addItem:[NSMenuItem separatorItem]];
        return;
    }
    NSMenuItem *item = [statusItem.menu addItemWithTitle:string(p, n)
                                                  action:@selector(command:)
                                           keyEquivalent:@""];
    item.target = NSApp.delegate;
    item.tag = id;
    item.state = state > 0 ? NSControlStateValueOn : NSControlStateValueOff;
}
void pal_run(void) {
    @autoreleasepool {
        [NSApplication sharedApplication];
        [NSApp setActivationPolicy:NSApplicationActivationPolicyAccessory];
        static PalDelegate *delegate;
        delegate = [PalDelegate new];
        NSApp.delegate = delegate;
        [NSApp run];
        (void)delegate;
    }
}

#import <ScreenCaptureKit/ScreenCaptureKit.h>
extern void rust_capture(const void *, int, int, float, int, int, const int *, size_t);
extern void rust_editor(int, int, int, uint32_t);
static NSRect shotFrame;
static CGFloat shotScale;
static NSMutableArray<NSWindow *> *editors;
static NSArray<NSScreen *> *shotScreens;
// AppKit uses bottom-left points, the editor uses top-left pixels.
static CGRect shotRect(NSRect frame) {
    return CGRectMake(round((NSMinX(frame) - NSMinX(shotFrame)) * shotScale),
                      round((NSMaxY(shotFrame) - NSMaxY(frame)) * shotScale),
                      round(frame.size.width * shotScale), round(frame.size.height * shotScale));
}
void pal_blend(CGContextRef dst, CGContextRef src, int x, int y) {
    CGImageRef image = CGBitmapContextCreateImage(src);
    CGFloat h = CGImageGetHeight(image);
    CGContextSaveGState(dst);
    CGContextTranslateCTM(dst, x, y + h);
    CGContextScaleCTM(dst, 1, -1);
    CGContextDrawImage(dst, CGRectMake(0, 0, CGImageGetWidth(image), h), image);
    CGContextRestoreGState(dst);
    CGImageRelease(image);
}
void pal_triangle(CGContextRef ctx, const float *p, uint32_t c) {
    CGContextSetRGBFillColor(ctx, (c >> 24) / 255., ((c >> 16) & 255) / 255., ((c >> 8) & 255) / 255.,
                             (c & 255) / 255.);
    CGContextMoveToPoint(ctx, p[0], p[1]);
    CGContextAddLineToPoint(ctx, p[2], p[3]);
    CGContextAddLineToPoint(ctx, p[4], p[5]);
    CGContextFillPath(ctx);
}
void pal_dashed(CGContextRef ctx, float x, float y, float w, float h, float line, float dash, float gap,
                uint32_t c) {
    CGContextSaveGState(ctx);
    CGContextSetRGBStrokeColor(ctx, (c >> 24) / 255., ((c >> 16) & 255) / 255., ((c >> 8) & 255) / 255.,
                               (c & 255) / 255.);
    CGFloat pattern[] = {dash, gap};
    CGContextSetLineDash(ctx, 0, pattern, 2);
    CGContextStrokeRectWithWidth(ctx, CGRectMake(x, y, w, h), line);
    CGContextRestoreGState(ctx);
}
@interface ShotView : NSView
@end
@implementation ShotView
- (BOOL)isFlipped {
    return YES;
}
- (BOOL)wantsUpdateLayer {
    return YES;
}
- (void)updateLayer {
}
- (BOOL)acceptsFirstResponder {
    return YES;
}
- (void)pointer:(NSEvent *)e kind:(int)kind {
    NSPoint pos = [self.window convertPointToScreen:e.locationInWindow];
    rust_editor(kind, (pos.x - NSMinX(shotFrame)) * shotScale, (NSMaxY(shotFrame) - pos.y) * shotScale, 0);
}
- (void)mouseDown:(NSEvent *)e {
    [self pointer:e kind:e.clickCount > 1 ? 0 : 1];
}
- (void)mouseUp:(NSEvent *)e {
    [self pointer:e kind:3];
}
- (void)rightMouseDown:(NSEvent *)e {
    [self pointer:e kind:4];
}
- (void)mouseMoved:(NSEvent *)e {
    [self pointer:e kind:2];
}
- (void)mouseDragged:(NSEvent *)e {
    [self pointer:e kind:2];
}
- (void)scrollWheel:(NSEvent *)e {
    rust_editor(5, 0, 0, e.scrollingDeltaY > 0 ? 0x780000 : 0xff880000);
}
- (void)keyDown:(NSEvent *)e {
    uint32_t key = e.keyCode < sizeof(codes) / sizeof(codes[0]) ? codes[e.keyCode] : 0;
    rust_editor(7, 0, 0, key);
    if (key == 8)
        rust_editor(6, 0, 0, 8);
    else if (!(pal_mods() & 20)) {
        NSData *data = [e.characters dataUsingEncoding:NSUTF32LittleEndianStringEncoding];
        const uint32_t *chars = data.bytes;
        for (size_t i = 0; i < data.length / 4; i++)
            if (chars[i] >= 32 && !(chars[i] >= 0xf700 && chars[i] <= 0xf8ff))
                rust_editor(6, 0, 0, chars[i]);
    }
}
- (void)pick:(NSColorPanel *)panel {
    NSColor *c = [panel.color colorUsingColorSpace:NSColorSpace.sRGBColorSpace];
    rust_editor(8, 0, 0,
                ((uint32_t)round(c.redComponent * 255) << 16) |
                    ((uint32_t)round(c.greenComponent * 255) << 8) | (uint32_t)round(c.blueComponent * 255));
}
@end
void pal_color(void) {
    NSWindow *editor = editors.firstObject;
    NSColorPanel *p = NSColorPanel.sharedColorPanel;
    [p setTarget:editor.contentView];
    [p setAction:@selector(pick:)];
    p.level = editor.level + 1;
    [p makeKeyAndOrderFront:nil];
}
void pal_editor(CGContextRef canvas) {
    if (!canvas) {
        for (NSWindow *w in editors)
            [w orderOut:nil];
        return;
    }
    if (!editors) {
        editors = [NSMutableArray new];
        for (NSScreen *screen in shotScreens) {
            NSWindow *w = [[PalWindow alloc] initWithContentRect:screen.frame
                                                       styleMask:NSWindowStyleMaskBorderless
                                                         backing:NSBackingStoreBuffered
                                                           defer:NO];
            w.releasedWhenClosed = NO;
            w.acceptsMouseMovedEvents = YES;
            w.level = NSMainMenuWindowLevel + 2;
            w.contentView = [ShotView new];
            w.contentView.wantsLayer = YES;
            [w makeFirstResponder:w.contentView];
            [editors addObject:w];
        }
    }
    CGImageRef image = CGBitmapContextCreateImage(canvas);
    [CATransaction begin];
    [CATransaction setDisableActions:YES];
    NSWindow *focus = editors.firstObject;
    for (NSWindow *w in editors) {
        CGImageRef part = CGImageCreateWithImageInRect(image, shotRect(w.frame));
        w.contentView.layer.contents = (__bridge id)part;
        if (part)
            CGImageRelease(part);
        if (NSPointInRect(NSEvent.mouseLocation, w.frame))
            focus = w;
    }
    [CATransaction commit];
    CGImageRelease(image);
    if (!focus.visible) {
        [NSApp activateIgnoringOtherApps:YES];
        for (NSWindow *w in editors)
            [w orderFront:nil];
        [focus makeKeyAndOrderFront:nil];
    }
}
void pal_editor_close(void) {
    if (NSColorPanel.sharedColorPanelExists) {
        [NSColorPanel.sharedColorPanel orderOut:nil];
        [NSColorPanel.sharedColorPanel setTarget:nil];
    }
    for (NSWindow *w in editors)
        [w close];
    editors = nil;
    shotScreens = nil;
}
bool pal_png(const void *p, size_t n) {
    [NSPasteboard.generalPasteboard clearContents];
    return [NSPasteboard.generalPasteboard setData:[NSData dataWithBytes:p length:n]
                                           forType:NSPasteboardTypePNG];
}

// Only the first complete frame is used. Screen pixels never leave process memory.
@interface ShotOutput : NSObject <SCStreamOutput, SCStreamDelegate>
@property(nonatomic, strong) NSMutableDictionary<NSValue *, SCStream *> *streams;
@property(nonatomic, strong) NSMutableData *pixels;
@property(nonatomic, strong) NSMutableData *rects;
@property(nonatomic) int width, height;
@end
static ShotOutput *pendingShot;
@implementation ShotOutput
- (void)finish:(BOOL)success {
    if (self != pendingShot)
        return;
    pendingShot = nil;
    for (SCStream *s in self.streams.allValues)
        [s stopCaptureWithCompletionHandler:nil];
    [self.streams removeAllObjects];
    NSPoint pointer = NSEvent.mouseLocation;
    rust_capture(success ? self.pixels.bytes : NULL, self.width, self.height, shotScale,
                 (pointer.x - NSMinX(shotFrame)) * shotScale, (NSMaxY(shotFrame) - pointer.y) * shotScale,
                 self.rects.bytes, shotScreens.count);
    self.pixels = nil;
    if (!success)
        shotScreens = nil;
}
- (void)stream:(SCStream *)stream
    didOutputSampleBuffer:(CMSampleBufferRef)sample
                   ofType:(SCStreamOutputType)type {
    if (self != pendingShot || !CMSampleBufferIsValid(sample))
        return;
    CVPixelBufferRef image = CMSampleBufferGetImageBuffer(sample);
    if (!image)
        return;
    NSArray *attachments = (__bridge NSArray *)CMSampleBufferGetSampleAttachmentsArray(sample, NO);
    NSNumber *status = attachments.firstObject[SCStreamFrameInfoStatus];
    if (!status || status.integerValue != SCFrameStatusComplete)
        return;
    NSValue *key = [self.streams allKeysForObject:stream].firstObject;
    if (!key)
        return;
    CGRect rect = key.rectValue;
    size_t x = rect.origin.x, y = rect.origin.y, w = rect.size.width, h = rect.size.height;
    if (!self.pixels || x + w > self.width || y + h > self.height || CVPixelBufferGetWidth(image) != w ||
        CVPixelBufferGetHeight(image) != h ||
        CVPixelBufferGetPixelFormatType(image) != kCVPixelFormatType_32BGRA ||
        CVPixelBufferLockBaseAddress(image, kCVPixelBufferLock_ReadOnly)) {
        [self finish:NO];
        return;
    }
    size_t stride = CVPixelBufferGetBytesPerRow(image);
    const uint8_t *base = CVPixelBufferGetBaseAddress(image);
    uint8_t *dest = self.pixels.mutableBytes;
    for (size_t row = 0; row < h; row++)
        memcpy(dest + ((row + y) * self.width + x) * 4, base + row * stride, w * 4);
    CVPixelBufferUnlockBaseAddress(image, kCVPixelBufferLock_ReadOnly);
    [self.streams removeObjectForKey:key];
    [stream stopCaptureWithCompletionHandler:nil];
    if (!self.streams.count)
        [self finish:YES];
}
- (void)stream:(SCStream *)stream didStopWithError:(NSError *)error {
    dispatch_async(dispatch_get_main_queue(), ^{
      if ([self.streams.allValues containsObject:stream])
          [self finish:NO];
    });
}
@end
void pal_capture(bool hide_app) {
    shotScreens = NSScreen.screens;
    shotFrame = shotScreens.firstObject.frame;
    shotScale = 1;
    for (NSScreen *s in shotScreens) {
        shotFrame = NSUnionRect(shotFrame, s.frame);
        shotScale = MAX(shotScale, s.backingScaleFactor);
    }
    ShotOutput *out = [ShotOutput new];
    pendingShot = out;
    out.streams = [NSMutableDictionary new];
    out.rects = [NSMutableData new];
    // Bound the canvas and its compositing buffers for sparse monitor layouts.
    if (NSWidth(shotFrame) * NSHeight(shotFrame) * shotScale * shotScale > 48000000)
        shotScale = 1;
    out.width = NSWidth(shotFrame) * shotScale;
    out.height = NSHeight(shotFrame) * shotScale;
    if (!shotScreens.count || out.width <= 0 || out.height <= 0 ||
        (int64_t)out.width * out.height > 48000000) {
        [out finish:NO];
        return;
    }
    [SCShareableContent
        getShareableContentExcludingDesktopWindows:NO
                               onScreenWindowsOnly:YES
                                 completionHandler:^(SCShareableContent *content, NSError *error) {
                                   dispatch_async(dispatch_get_main_queue(), ^{
                                     if (out != pendingShot)
                                         return;
                                     if (!content) {
                                         [out finish:NO];
                                         return;
                                     }
                                     out.pixels =
                                         [NSMutableData dataWithLength:(size_t)out.width * out.height * 4];
                                     if (!out.pixels) {
                                         [out finish:NO];
                                         return;
                                     }
                                     NSMutableArray *excluded = [NSMutableArray new];
                                     if (hide_app) {
                                         for (SCRunningApplication *app in content.applications)
                                             if (app.processID == getpid())
                                                 [excluded addObject:app];
                                     }
                                     for (NSScreen *screen in shotScreens) {
                                         CGDirectDisplayID displayID =
                                             [screen.deviceDescription[@"NSScreenNumber"] unsignedIntValue];
                                         SCDisplay *display = nil;
                                         for (SCDisplay *d in content.displays)
                                             if (d.displayID == displayID) {
                                                 display = d;
                                                 break;
                                             }
                                         if (!display) {
                                             [out finish:NO];
                                             return;
                                         }
                                         CGRect rect = shotRect(screen.frame);
                                         int r[] = {rect.origin.x, rect.origin.y, rect.size.width,
                                                    rect.size.height};
                                         [out.rects appendBytes:r length:sizeof(r)];
                                         NSValue *key = [NSValue valueWithRect:rect];
                                         if (out.streams[key])
                                             continue;
                                         SCContentFilter *filter =
                                             [[SCContentFilter alloc] initWithDisplay:display
                                                                excludingApplications:excluded
                                                                     exceptingWindows:@[]];
                                         SCStreamConfiguration *config = [SCStreamConfiguration new];
                                         config.width = r[2];
                                         config.height = r[3];
                                         config.showsCursor = NO;
                                         config.pixelFormat = kCVPixelFormatType_32BGRA;
                                         SCStream *stream = [[SCStream alloc] initWithFilter:filter
                                                                               configuration:config
                                                                                    delegate:out];
                                         out.streams[key] = stream;
                                         if (![stream addStreamOutput:out
                                                                 type:SCStreamOutputTypeScreen
                                                   sampleHandlerQueue:dispatch_get_main_queue()
                                                                error:NULL]) {
                                             [out finish:NO];
                                             return;
                                         }
                                         [stream startCaptureWithCompletionHandler:^(NSError *err) {
                                           if (err)
                                               dispatch_async(dispatch_get_main_queue(), ^{
                                                 [out finish:NO];
                                               });
                                         }];
                                     }
                                     dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 5 * NSEC_PER_SEC),
                                                    dispatch_get_main_queue(), ^{
                                                      [out finish:NO];
                                                    });
                                   });
                                 }];
}
#import <os/lock.h>
static os_unfair_lock audioLock = OS_UNFAIR_LOCK_INIT;
static float samples[4096];
static size_t available;
size_t pal_audio_read(float *dest, size_t cap) {
    os_unfair_lock_lock(&audioLock);
    size_t n = MIN(cap, available);
    memcpy(dest, samples, n * sizeof(float));
    memset(samples, 0, available * sizeof(float));
    available = 0;
    os_unfair_lock_unlock(&audioLock);
    return n;
}
@interface BeatOutput : NSObject <SCStreamOutput, SCStreamDelegate>
@property(nonatomic, strong) SCStream *stream;
@end
static BeatOutput *beatOutput;
@implementation BeatOutput
- (void)stream:(SCStream *)stream
    didOutputSampleBuffer:(CMSampleBufferRef)sample
                   ofType:(SCStreamOutputType)type {
    if (type != SCStreamOutputTypeAudio || !CMSampleBufferIsValid(sample))
        return;
    const AudioStreamBasicDescription *format =
        CMAudioFormatDescriptionGetStreamBasicDescription(CMSampleBufferGetFormatDescription(sample));
    if (!format || !(format->mFormatFlags & kAudioFormatFlagIsFloat) || format->mBitsPerChannel != 32)
        return;
    CMBlockBufferRef block = NULL;
    struct {
        AudioBufferList list;
        AudioBuffer second;
    } buffers;
    if (CMSampleBufferGetAudioBufferListWithRetainedBlockBuffer(sample, NULL, &buffers.list, sizeof(buffers),
                                                                NULL, NULL, 0, &block))
        return;
    AudioBufferList *audio = &buffers.list;
    size_t count = CMSampleBufferGetNumSamples(sample);
    os_unfair_lock_lock(&audioLock);
    for (size_t i = 0; i < count && available < 4096; i++) {
        float sum = 0;
        uint32_t channels = 0;
        for (uint32_t k = 0; k < audio->mNumberBuffers; k++) {
            AudioBuffer b = audio->mBuffers[k];
            if (!b.mData || (i + 1) * b.mNumberChannels * sizeof(float) > b.mDataByteSize)
                continue;
            for (uint32_t j = 0; j < b.mNumberChannels; j++) {
                sum += ((const float *)b.mData)[i * b.mNumberChannels + j];
                channels++;
            }
        }
        if (channels)
            samples[available++] = sum / channels;
    }
    os_unfair_lock_unlock(&audioLock);
    CFRelease(block);
}
@end
void pal_audio_start(bool on) {
    dispatch_async(dispatch_get_main_queue(), ^{
      [beatOutput.stream stopCaptureWithCompletionHandler:nil];
      beatOutput.stream = nil;
      beatOutput = nil;
      if (!on)
          return;
      BeatOutput *out = [BeatOutput new];
      beatOutput = out;
      [SCShareableContent
          getShareableContentExcludingDesktopWindows:YES
                                 onScreenWindowsOnly:YES
                                   completionHandler:^(SCShareableContent *content, NSError *error) {
                                     dispatch_async(dispatch_get_main_queue(), ^{
                                       if (beatOutput != out || !content.displays.count)
                                           return;
                                       SCContentFilter *filter = [[SCContentFilter alloc]
                                            initWithDisplay:content.displays.firstObject
                                           excludingWindows:@[]];
                                       SCStreamConfiguration *config = [SCStreamConfiguration new];
                                       config.capturesAudio = YES;
                                       config.excludesCurrentProcessAudio = YES;
                                       config.sampleRate = 48000;
                                       config.channelCount = 2;
                                       config.width = 2;
                                       config.height = 2;
                                       config.minimumFrameInterval = CMTimeMake(1, 1);
                                       out.stream = [[SCStream alloc] initWithFilter:filter
                                                                       configuration:config
                                                                            delegate:out];
                                       // No video output is registered for the beat monitor.
                                       if ([out.stream addStreamOutput:out
                                                                  type:SCStreamOutputTypeAudio
                                                    sampleHandlerQueue:dispatch_queue_create(
                                                                           "com.vaban.pixelpal.beat", NULL)
                                                                 error:NULL]) {
                                           [out.stream startCaptureWithCompletionHandler:nil];
                                       }
                                     });
                                   }];
    });
}

#import <ImageIO/ImageIO.h>
static id axValue(AXUIElementRef element, CFStringRef key) {
    CFTypeRef value = NULL;
    if (AXUIElementCopyAttributeValue(element, key, &value) != kAXErrorSuccess)
        return nil;
    return CFBridgingRelease(value);
}
static void bannerText(AXUIElementRef element, NSMutableArray *lines, int depth, int *budget) {
    if (depth > 9 || --*budget < 0)
        return;
    if ([axValue(element, kAXRoleAttribute) isEqual:@"AXStaticText"]) {
        id value = axValue(element, kAXValueAttribute);
        if ([value isKindOfClass:NSString.class] && [value length] && ![lines containsObject:value])
            [lines addObject:value];
        return;
    }
    for (id child in axValue(element, kAXChildrenAttribute)) {
        bannerText((__bridge AXUIElementRef)child, lines, depth + 1, budget);
    }
}
// Only inspect compact on-screen Notification Center banners. Never open history.
char *pal_banners(void) {
    @autoreleasepool {
        if (!AXIsProcessTrusted())
            return NULL;
        NSRunningApplication *center =
            [NSRunningApplication runningApplicationsWithBundleIdentifier:@"com.apple.notificationcenterui"]
                .firstObject;
        if (!center)
            return NULL;
        AXUIElementRef app = AXUIElementCreateApplication(center.processIdentifier);
        AXUIElementSetMessagingTimeout(app, 0.2);
        NSArray *windows = axValue(app, kAXWindowsAttribute);
        CFRelease(app);
        NSMutableArray *items = [NSMutableArray new];
        for (id value in windows) {
            AXUIElementRef win = (__bridge AXUIElementRef)value;
            id size = axValue(win, kAXSizeAttribute);
            CGSize bounds;
            if (!size || CFGetTypeID((__bridge CFTypeRef)size) != AXValueGetTypeID() ||
                !AXValueGetValue((__bridge AXValueRef)size, kAXValueCGSizeType, &bounds))
                continue;
            if (bounds.width < 180 || bounds.width > 620 || bounds.height > 240 || bounds.height < 30)
                continue;
            NSMutableArray *lines = [NSMutableArray new];
            int budget = 64;
            bannerText(win, lines, 0, &budget);
            if (lines.count > 1)
                [items addObject:lines];
        }
        NSData *data = [NSJSONSerialization dataWithJSONObject:items options:0 error:NULL];
        return data ? strndup(data.bytes, data.length) : NULL;
    }
}
bool pal_clip_image(uint32_t *dimensions) {
    @autoreleasepool {
        NSPasteboard *pb = NSPasteboard.generalPasteboard;
        NSString *type = [pb availableTypeFromArray:@[ NSPasteboardTypePNG, NSPasteboardTypeTIFF ]];
        if (!type)
            return false;
        NSData *data = [pb dataForType:type];
        if (!data)
            return false;
        CGImageSourceRef src = CGImageSourceCreateWithData((__bridge CFDataRef)data, NULL);
        if (!src)
            return false;
        NSDictionary *props = CFBridgingRelease(CGImageSourceCopyPropertiesAtIndex(src, 0, NULL));
        CFRelease(src);
        dimensions[0] = [props[(__bridge NSString *)kCGImagePropertyPixelWidth] unsignedIntValue];
        dimensions[1] = [props[(__bridge NSString *)kCGImagePropertyPixelHeight] unsignedIntValue];
        return dimensions[0] && dimensions[1];
    }
}
uint8_t *pal_clip_image_png(size_t *out_len) {
    if (out_len)
        *out_len = 0;
    @autoreleasepool {
        NSPasteboard *pb = NSPasteboard.generalPasteboard;
        NSString *type = [pb availableTypeFromArray:@[ NSPasteboardTypePNG, NSPasteboardTypeTIFF ]];
        if (!type)
            return NULL;
        NSData *data = [pb dataForType:type];
        if (!data || data.length < 40)
            return NULL;
        NSData *pngData = nil;
        if ([type isEqualToString:NSPasteboardTypePNG]) {
            pngData = data;
        } else {
            if (data.length > 64 * 1024 * 1024)
                return NULL;
            CGImageSourceRef src = CGImageSourceCreateWithData((__bridge CFDataRef)data, NULL);
            if (!src)
                return NULL;
            NSDictionary *props = CFBridgingRelease(CGImageSourceCopyPropertiesAtIndex(src, 0, NULL));
            CFRelease(src);
            NSInteger metaW = [props[(__bridge NSString *)kCGImagePropertyPixelWidth] integerValue];
            NSInteger metaH = [props[(__bridge NSString *)kCGImagePropertyPixelHeight] integerValue];
            if (metaW <= 0 || metaH <= 0 || metaW > 8192 || metaH > 8192 ||
                (uint64_t)metaW * (uint64_t)metaH > 36000000ULL)
                return NULL;
            NSBitmapImageRep *rep = [NSBitmapImageRep imageRepWithData:data];
            if (!rep)
                return NULL;
            NSInteger w = [rep pixelsWide];
            NSInteger h = [rep pixelsHigh];
            if (w <= 0 || h <= 0 || w > 8192 || h > 8192 || (uint64_t)w * (uint64_t)h > 36000000ULL)
                return NULL;
            pngData = [rep representationUsingType:NSBitmapImageFileTypePNG properties:@{}];
        }
        if (!pngData || pngData.length < 40 || pngData.length > 24 * 1024 * 1024)
            return NULL;
        uint8_t *buf = malloc(pngData.length);
        if (!buf)
            return NULL;
        memcpy(buf, pngData.bytes, pngData.length);
        if (out_len)
            *out_len = pngData.length;
        return buf;
    }
}
void pal_free_bytes(uint8_t *ptr) {
    free(ptr);
}

#import <CoreServices/CoreServices.h>
#include <stdio.h>
void pal_quit(void) {
    dispatch_async(dispatch_get_main_queue(), ^{ [NSApp terminate:nil]; });
}

bool pal_swap_apps(const char *current, const char *candidate) {
    return renamex_np(current, candidate, RENAME_SWAP) == 0;
}

// Keep the normal macOS first-launch assessment for downloaded builds.
bool pal_mark_download(const char *path, const char *url) {
    @autoreleasepool {
        NSURL *file = [NSURL fileURLWithFileSystemRepresentation:path isDirectory:YES relativeToURL:nil];
        NSDictionary *properties = @{
            (__bridge NSString *)kLSQuarantineTypeKey: (__bridge NSString *)kLSQuarantineTypeWebDownload,
            (__bridge NSString *)kLSQuarantineDataURLKey: [NSURL URLWithString:[NSString stringWithUTF8String:url]],
            (__bridge NSString *)kLSQuarantineAgentNameKey: @"Pixel Pal"
        };
        return [file setResourceValue:properties forKey:NSURLQuarantinePropertiesKey error:nil];
    }
}
