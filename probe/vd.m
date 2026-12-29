#import <Cocoa/Cocoa.h>
@interface CGVirtualDisplayDescriptor : NSObject
@property(retain) dispatch_queue_t queue;
@property(retain) NSString *name;
@property unsigned maxPixelsWide, maxPixelsHigh, serialNum, productID, vendorID;
@property CGSize sizeInMillimeters;
@end
@interface CGVirtualDisplayMode : NSObject
- (instancetype)initWithWidth:(unsigned)w height:(unsigned)h refreshRate:(double)r;
@end
@interface CGVirtualDisplaySettings : NSObject
@property(retain) NSArray *modes;
@property unsigned hiDPI;
@end
@interface CGVirtualDisplay : NSObject
- (instancetype)initWithDescriptor:(id)d;
- (BOOL)applySettings:(id)s;
@property(readonly) CGDirectDisplayID displayID;
@end
int main(void) {
  CGVirtualDisplayDescriptor *d = [[NSClassFromString(@"CGVirtualDisplayDescriptor") alloc] init];
  d.queue = dispatch_get_global_queue(0, 0);
  d.name = @"Probe 2x";
  d.maxPixelsWide = 2560; d.maxPixelsHigh = 1600;
  d.sizeInMillimeters = CGSizeMake(300, 190);
  d.serialNum = 1; d.productID = 0x1234; d.vendorID = 0x3456;
  CGVirtualDisplay *v = [[NSClassFromString(@"CGVirtualDisplay") alloc] initWithDescriptor:d];
  CGVirtualDisplaySettings *s = [[NSClassFromString(@"CGVirtualDisplaySettings") alloc] init];
  s.hiDPI = 1;
  s.modes = @[ [[NSClassFromString(@"CGVirtualDisplayMode") alloc] initWithWidth:1280 height:800 refreshRate:60] ];
  BOOL ok = [v applySettings:s];
  sleep(2);
  CGRect b = CGDisplayBounds(v.displayID);
  CGDisplayModeRef m = CGDisplayCopyDisplayMode(v.displayID);
  printf("DISPLAY ok=%d id=%u x=%g y=%g w=%g h=%g pixels=%zu\n", ok, v.displayID, b.origin.x, b.origin.y,
         b.size.width, b.size.height, m ? CGDisplayModeGetPixelWidth(m) : 0);
  fflush(stdout);
  sleep(40);
}
