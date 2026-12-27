#import <AppKit/AppKit.h>
#import <IOSurface/IOSurface.h>
#import <QuartzCore/QuartzCore.h>
#include <dispatch/dispatch.h>
#include <stdbool.h>
#include <stdint.h>

@interface GPSurfaceLayerHost : NSObject
@property(nonatomic, weak) NSView *view;
@property(nonatomic, strong) CALayer *layer;
@property(nonatomic) CGRect rect;
@property(nonatomic) BOOL wantVisible;
@property(nonatomic) BOOL hasFrame;
- (void)syncGeometry;
@end

@implementation GPSurfaceLayerHost
- (void)syncGeometry {
    NSView *view = self.view;
    CALayer *parent = view.layer;
    CALayer *layer = self.layer;
    if (!view || !parent || !layer) {
        layer.hidden = YES;
        return;
    }
    if (layer.superlayer != parent) {
        [parent addSublayer:layer];
    }
    CGFloat scale = view.window ? view.window.backingScaleFactor : 0.0;
    if (scale <= 0.0 && NSScreen.mainScreen) {
        scale = NSScreen.mainScreen.backingScaleFactor;
    }
    if (scale <= 0.0) {
        scale = 2.0;
    }
    if (layer.contentsScale != scale) {
        layer.contentsScale = scale;
    }
    CGRect r = self.rect;
    CGFloat layerX = view.bounds.origin.x + r.origin.x;
    CGFloat layerY = parent.geometryFlipped
        ? (view.bounds.origin.y + r.origin.y)
        : (NSMaxY(view.bounds) - r.origin.y - r.size.height);
    CGRect target = CGRectMake(layerX, layerY, r.size.width, r.size.height);
    if (!CGRectEqualToRect(layer.frame, target)) {
        layer.frame = target;
    }
    BOOL shouldShow = self.wantVisible && self.hasFrame && r.size.width > 0.5 && r.size.height > 0.5;
    if (layer.hidden == shouldShow) {
        layer.hidden = !shouldShow;
    }
}
@end

void *glidepod_iosurface_create_bgra(uint32_t width, uint32_t height, size_t *out_bytes_per_row) {
    if (width == 0 || height == 0 || width > 4096 || height > 4096) {
        return NULL;
    }
    size_t min_bpr = (size_t)width * 4;
    size_t aligned_bpr = IOSurfaceAlignProperty(kIOSurfaceBytesPerRow, min_bpr);
    if (aligned_bpr < min_bpr) {
        aligned_bpr = (min_bpr + 63) & ~(size_t)63;
    }
    size_t alloc_size = aligned_bpr * (size_t)height;
    NSDictionary *props = @{
        (id)kIOSurfaceWidth : @(width),
        (id)kIOSurfaceHeight : @(height),
        (id)kIOSurfaceBytesPerElement : @(4),
        (id)kIOSurfaceBytesPerRow : @(aligned_bpr),
        (id)kIOSurfaceAllocSize : @(alloc_size),
        (id)kIOSurfacePixelFormat : @(0x42475241), // 'BGRA'
    };
    IOSurfaceRef surface = IOSurfaceCreate((__bridge CFDictionaryRef)props);
    if (!surface) {
        return NULL;
    }
    if (out_bytes_per_row) {
        *out_bytes_per_row = IOSurfaceGetBytesPerRow(surface);
    }
    return (void *)surface;
}

uint8_t *glidepod_iosurface_lock_write(void *raw_surface, size_t *out_bytes_per_row, size_t *out_alloc_size) {
    if (!raw_surface) {
        return NULL;
    }
    IOSurfaceRef surface = (IOSurfaceRef)raw_surface;
    if (IOSurfaceLock(surface, 0, NULL) != kIOReturnSuccess) {
        return NULL;
    }
    if (out_bytes_per_row) {
        *out_bytes_per_row = IOSurfaceGetBytesPerRow(surface);
    }
    if (out_alloc_size) {
        *out_alloc_size = IOSurfaceGetAllocSize(surface);
    }
    return (uint8_t *)IOSurfaceGetBaseAddress(surface);
}

void glidepod_iosurface_unlock_write(void *raw_surface) {
    if (raw_surface) {
        IOSurfaceUnlock((IOSurfaceRef)raw_surface, 0, NULL);
    }
}

bool glidepod_iosurface_is_in_use(void *raw_surface) {
    if (!raw_surface) {
        return false;
    }
    return IOSurfaceIsInUse((IOSurfaceRef)raw_surface) != false;
}

void *glidepod_iosurface_retain(void *raw_surface) {
    if (raw_surface) {
        CFRetain((CFTypeRef)raw_surface);
    }
    return raw_surface;
}

void glidepod_iosurface_release(void *raw_surface) {
    if (raw_surface) {
        CFRelease((CFTypeRef)raw_surface);
    }
}

void *glidepod_surface_layer_new(void *raw_view) {
    NSCAssert(NSThread.isMainThread, @"SurfaceLayer must be created on the main thread");
    NSView *view = (__bridge NSView *)raw_view;
    if (!view) {
        return NULL;
    }
    [view setWantsLayer:YES];
    GPSurfaceLayerHost *host = [GPSurfaceLayerHost new];
    host.view = view;
    CALayer *layer = [CALayer layer];
    layer.contentsGravity = kCAGravityResizeAspect;
    layer.magnificationFilter = kCAFilterLinear;
    layer.minificationFilter = kCAFilterTrilinear;
    layer.opaque = YES;
    layer.hidden = YES;
    CGFloat bg[4] = {0x17 / 255.0, 0x17 / 255.0, 0x19 / 255.0, 1.0};
    CGColorSpaceRef cs = CGColorSpaceCreateDeviceRGB();
    if (cs) {
        CGColorRef color = CGColorCreate(cs, bg);
        if (color) {
            layer.backgroundColor = color;
            CGColorRelease(color);
        }
        CGColorSpaceRelease(cs);
    }
    NSNull *off = [NSNull null];
    layer.actions = @{
        @"contents" : off,
        @"bounds" : off,
        @"position" : off,
        @"frame" : off,
        @"hidden" : off,
        @"contentsScale" : off,
        @"sublayers" : off,
        @"onOrderIn" : off,
        @"onOrderOut" : off,
    };
    host.layer = layer;
    if (view.layer) {
        [view.layer addSublayer:layer];
    }
    return (__bridge_retained void *)host;
}

void glidepod_surface_layer_configure(void *raw_host, double x, double y, double w, double h, bool visible) {
    NSCAssert(NSThread.isMainThread, @"SurfaceLayer must be configured on the main thread");
    if (!raw_host) {
        return;
    }
    GPSurfaceLayerHost *host = (__bridge GPSurfaceLayerHost *)raw_host;
    host.rect = CGRectMake(x, y, w, h);
    host.wantVisible = visible;
    [CATransaction begin];
    [CATransaction setDisableActions:YES];
    [host syncGeometry];
    [CATransaction commit];
}

void glidepod_surface_layer_present(void *raw_host, void *raw_surface) {
    NSCAssert(NSThread.isMainThread, @"SurfaceLayer must present on the main thread");
    if (!raw_host) {
        return;
    }
    GPSurfaceLayerHost *host = (__bridge GPSurfaceLayerHost *)raw_host;
    [CATransaction begin];
    [CATransaction setDisableActions:YES];
    id nextContents = (__bridge id)raw_surface;
    if (host.layer.contents == nextContents && nextContents != nil) {
        host.layer.contents = nil;
    }
    host.layer.contents = nextContents;
    host.hasFrame = (raw_surface != NULL);
    [host syncGeometry];
    [CATransaction commit];
}

void glidepod_surface_layer_free(void *raw_host) {
    if (!raw_host) {
        return;
    }
    if (NSThread.isMainThread) {
        GPSurfaceLayerHost *host = (__bridge_transfer GPSurfaceLayerHost *)raw_host;
        [CATransaction begin];
        [CATransaction setDisableActions:YES];
        host.layer.contents = nil;
        [host.layer removeFromSuperlayer];
        [CATransaction commit];
    } else {
        // Never throw an Objective-C exception across extern "C" Drop::drop.
        uintptr_t addr = (uintptr_t)raw_host;
        dispatch_async(dispatch_get_main_queue(), ^{
            GPSurfaceLayerHost *host = (__bridge_transfer GPSurfaceLayerHost *)(void *)addr;
            [CATransaction begin];
            [CATransaction setDisableActions:YES];
            host.layer.contents = nil;
            [host.layer removeFromSuperlayer];
            [CATransaction commit];
        });
    }
}
