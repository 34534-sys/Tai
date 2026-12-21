// The bridge uses libobjc only at launch. Load GPU frameworks on first use.
#import <Metal/Metal.h>
#import <MetalPerformanceShaders/MetalPerformanceShaders.h>
#import <objc/runtime.h>
#include <dlfcn.h>
#include <pthread.h>

static id<MTLDevice> device;
static id<MTLCommandQueue> queue;
static Class descriptorClass, matrixClass, productClass;
static pthread_once_t once = PTHREAD_ONCE_INIT;

static void initialize(void) {
    @autoreleasepool {
        const char *disabled = getenv("TAI_DISABLE_METAL");
        if (disabled && strcmp(disabled,"1")==0) return;
        void *metal = dlopen("/System/Library/Frameworks/Metal.framework/Metal", RTLD_LOCAL | RTLD_NOW);
        void *mps = dlopen("/System/Library/Frameworks/MetalPerformanceShaders.framework/MetalPerformanceShaders", RTLD_LOCAL | RTLD_NOW);
        if (!metal || !mps) return;
        typedef id<MTLDevice> (*CreateDevice)(void) __attribute__((ns_returns_retained));
        CreateDevice create = (CreateDevice)dlsym(metal, "MTLCreateSystemDefaultDevice");
        bool (*supports)(id<MTLDevice>) = dlsym(mps, "MPSSupportsMTLDevice");
        if (!create || !supports) return;
        device = create();
        if (!device || !supports(device)) return;
        descriptorClass = objc_getClass("MPSMatrixDescriptor");
        matrixClass = objc_getClass("MPSMatrix");
        productClass = objc_getClass("MPSMatrixMultiplication");
        if (descriptorClass && matrixClass && productClass) queue = [device newCommandQueue];
    }
}
int tai_available(void) {
    @try {
        pthread_once(&once, initialize);
        return queue != nil;
    } @catch (id exception) { return 0; }
}
void *tai_buffer(size_t bytes, float **data) {
    @autoreleasepool {
        @try {
            if (!tai_available() || !bytes || bytes > device.maxBufferLength) return NULL;
            id<MTLBuffer> buf = [device newBufferWithLength:bytes options:MTLResourceStorageModeShared];
            if (!buf || !buf.contents) return NULL;
            *data = buf.contents;
            return (__bridge_retained void *)buf;
        } @catch (id exception) { return NULL; }
    }
}
void tai_release(void *ptr) {
    @autoreleasepool { id owner = (__bridge_transfer id)ptr; (void)owner; }
}
static MPSMatrix *matrix(void *ptr, size_t first, size_t m, size_t n, size_t count) {
    id<MTLBuffer> buf = (__bridge id<MTLBuffer>)ptr;
    size_t stride = m*n*sizeof(float);
    if (!stride || first > buf.length / stride || count > buf.length / stride - first) return nil;
    MPSMatrixDescriptor *desc = [descriptorClass matrixDescriptorWithRows:m columns:n matrices:count
        rowBytes:n*sizeof(float) matrixBytes:stride dataType:MPSDataTypeFloat32];
    if (!desc) return nil;
    return [[matrixClass alloc] initWithBuffer:buf offset:first*stride descriptor:desc];
}
// For broadcasting, pairs stores two input matrix numbers per result.
// Otherwise submit the full batch in one MPS encode.
int tai_product(void *a, void *b, void *c, size_t m, size_t k, size_t n,
                size_t start, size_t count, const size_t *pairs, int transpose) {
    const BOOL ta = transpose == 1, tb = transpose == 2;
    @autoreleasepool {
        @try {
            id<MTLCommandBuffer> cmd = [queue commandBuffer];
            MPSMatrixMultiplication *op = [[productClass alloc] initWithDevice:device
                transposeLeft:ta transposeRight:tb resultRows:m resultColumns:n
                interiorColumns:k alpha:1.0 beta:0.0];
            if (!cmd || !op) return 0;
            size_t width = pairs ? 1 : count;
            op.batchSize = width;
            for (size_t j = 0; j < count; j += width) {
                MPSMatrix *x = matrix(a, pairs ? pairs[2*j] : start, ta ? k : m, ta ? m : k, width);
                MPSMatrix *y = matrix(b, pairs ? pairs[2*j+1] : start, tb ? n : k, tb ? k : n, width);
                MPSMatrix *z = matrix(c, start+j, m, n, width);
                if (!x || !y || !z) return 0;
                [op encodeToCommandBuffer:cmd leftMatrix:x rightMatrix:y resultMatrix:z];
            }
            [cmd commit];
            [cmd waitUntilCompleted];
            return cmd.status == MTLCommandBufferStatusCompleted;
        } @catch (id exception) { return 0; }
    }
}

// The Rust owner supplies one extra Arc reference. It transfers only on
// success. Metal may execute this deallocator on a system worker thread.
void *tai_wrap(const float *bytes, size_t length, const void *owner,
               void (*release_owner)(const void *)) {
    @autoreleasepool {
        @try {
            size_t page = (size_t)getpagesize();
            if (!tai_available() || !device.hasUnifiedMemory || !length ||
                length > device.maxBufferLength || length % page || (uintptr_t)bytes % page) return NULL;
            __block const void *held = NULL;
            id<MTLBuffer> buf = [device newBufferWithBytesNoCopy:(void *)bytes length:length
                options:MTLResourceStorageModeShared deallocator:^(void *p, NSUInteger n) {
                    if (held) release_owner(held);
                }];
            if (!buf || buf.contents != bytes) return NULL;
            held = owner;
            return (__bridge_retained void *)buf;
        } @catch (id exception) { return NULL; }
    }
}
