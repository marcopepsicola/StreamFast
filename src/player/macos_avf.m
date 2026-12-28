#import <AVFoundation/AVFoundation.h>
#import <AudioToolbox/AudioToolbox.h>
#import <CoreMedia/CoreMedia.h>
#import <CoreVideo/CoreVideo.h>
#import <Foundation/Foundation.h>
#import <VideoToolbox/VideoToolbox.h>
#include <mach/mach_time.h>
#include <math.h>
#include <stdatomic.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct {
    bool h264;
    bool hevc;
    bool av1;
    bool vp9;
    bool aac;
    bool opus;
    bool flac;
    bool ac3;
    bool eac3;
    bool hdr10;
    bool hlg;
    bool dolby_vision;
    bool dolby_atmos;
    bool hdr_display_eligible;
    bool hardware_accelerated;
    char details[1024];
} SfCodecCaps;

typedef struct {
    char video_codec[16];
    char audio_codec[16];
    uint32_t width;
    uint32_t height;
    int32_t dynamic_range; // 0=SDR, 1=HDR10, 2=HDR10+, 3=HLG, 4=DolbyVision
    bool dolby_atmos;
} SfTrackInfo;

typedef struct {
    int32_t state; // 0=Idle, 1=Loading, 2=Playing, 3=Paused, 4=Ended, 5=Error
    double position_secs;
    double duration_secs;
    SfTrackInfo tracks;
    char error_msg[512];
} SfPlayerStatus;

static void sf_copy_cstr(char *dst, size_t dst_len, NSString *src) {
    if (!dst || dst_len == 0) return;
    if (!src) {
        dst[0] = '\0';
        return;
    }
    const char *utf8 = [src UTF8String];
    if (!utf8) {
        dst[0] = '\0';
        return;
    }
    strlcpy(dst, utf8, dst_len);
}

static void sf_fourcc_to_cstr(FourCharCode code, char *dst, size_t dst_len) {
    if (!dst || dst_len < 5) return;
    dst[0] = (char)((code >> 24) & 0xFF);
    dst[1] = (char)((code >> 16) & 0xFF);
    dst[2] = (char)((code >> 8) & 0xFF);
    dst[3] = (char)(code & 0xFF);
    dst[4] = '\0';
}

static bool sf_dec3_has_atmos(NSData *dec3) {
    if (!dec3 || dec3.length < 7) return false;
    const uint8_t *b = (const uint8_t *)dec3.bytes;
    // ETSI TS 102 366 Annex F: flag_ec3_extension_type_a + complexity_index_type_a
    return (b[5] & 0x01) != 0 && b[6] > 0;
}

static bool sf_verbatim_entry_has_dec3_atmos(CMFormatDescriptionRef desc) {
    CFDataRef verbatim = (CFDataRef)CMFormatDescriptionGetExtension(
        desc, kCMFormatDescriptionExtension_VerbatimISOSampleEntry);
    if (!verbatim) return false;
    const uint8_t *bytes = CFDataGetBytePtr(verbatim);
    CFIndex len = CFDataGetLength(verbatim);
    // AudioSampleEntry header is 8 (box header) + 28 (AudioSampleEntry fields) = 36 bytes
    CFIndex offset = 36;
    while (offset + 8 <= len) {
        uint32_t boxSize = ((uint32_t)bytes[offset] << 24) |
                           ((uint32_t)bytes[offset + 1] << 16) |
                           ((uint32_t)bytes[offset + 2] << 8) |
                           (uint32_t)bytes[offset + 3];
        if (boxSize < 8 || offset + (CFIndex)boxSize > len) break;
        if (memcmp(bytes + offset + 4, "dec3", 4) == 0 && boxSize >= 8 + 7) {
            NSData *d = [NSData dataWithBytes:bytes + offset + 8 length:boxSize - 8];
            if (sf_dec3_has_atmos(d)) return true;
        }
        offset += (CFIndex)boxSize;
    }
    return false;
}

static NSURL *sf_nsurl_from_cstr(const char *url_or_path) {
    if (!url_or_path || url_or_path[0] == '\0') return nil;
    NSString *s = [NSString stringWithUTF8String:url_or_path];
    if (!s) return nil;
    if ([s hasPrefix:@"http://"] || [s hasPrefix:@"https://"] || [s hasPrefix:@"file://"]) {
        return [NSURL URLWithString:s];
    }
    return [NSURL fileURLWithPath:s];
}

static void sf_inspect_asset(AVAsset *asset, SfTrackInfo *out) {
    memset(out, 0, sizeof(*out));
    if (!asset) return;

#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
    NSArray<AVAssetTrack *> *videoTracks = [asset tracksWithMediaType:AVMediaTypeVideo];
#pragma clang diagnostic pop
    if (videoTracks.count > 0) {
        AVAssetTrack *vt = videoTracks[0];
        for (id descObj in vt.formatDescriptions) {
            CMFormatDescriptionRef desc = (__bridge CMFormatDescriptionRef)descObj;
            FourCharCode sub = CMFormatDescriptionGetMediaSubType(desc);
            sf_fourcc_to_cstr(sub, out->video_codec, sizeof(out->video_codec));

            CMVideoDimensions dims = CMVideoFormatDescriptionGetDimensions(desc);
            if (dims.width > 0 && dims.height > 0) {
                out->width = (uint32_t)dims.width;
                out->height = (uint32_t)dims.height;
            }

            NSDictionary *atoms = (__bridge NSDictionary *)CMFormatDescriptionGetExtension(
                desc, kCMFormatDescriptionExtension_SampleDescriptionExtensionAtoms);
            if (sub == kCMVideoCodecType_DolbyVisionHEVC || sub == 'dvhe' ||
                (atoms && (atoms[@"dvvC"] != nil || atoms[@"dvcC"] != nil))) {
                out->dynamic_range = 4; // DolbyVision
            }

            if (out->dynamic_range == 0) {
                CFStringRef tf = (CFStringRef)CMFormatDescriptionGetExtension(
                    desc, kCMFormatDescriptionExtension_TransferFunction);
                CFStringRef alt_tf = (CFStringRef)CMFormatDescriptionGetExtension(
                    desc, kCMFormatDescriptionExtension_AlternativeTransferCharacteristics);
                if (tf && CFEqual(tf, kCMFormatDescriptionTransferFunction_SMPTE_ST_2084_PQ)) {
                    out->dynamic_range = 1; // HDR10
                } else if ((tf && CFEqual(tf, kCMFormatDescriptionTransferFunction_ITU_R_2100_HLG)) ||
                           (alt_tf && CFEqual(alt_tf, kCMFormatDescriptionTransferFunction_ITU_R_2100_HLG))) {
                    out->dynamic_range = 3; // HLG
                }
            }
            break;
        }
        if (out->width == 0 || out->height == 0) {
            CGSize sz = vt.naturalSize;
            if (sz.width > 0 && sz.height > 0) {
                out->width = (uint32_t)sz.width;
                out->height = (uint32_t)sz.height;
            }
        }
    }

#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
    NSArray<AVAssetTrack *> *audioTracks = [asset tracksWithMediaType:AVMediaTypeAudio];
#pragma clang diagnostic pop
    if (audioTracks.count > 0) {
        AVAssetTrack *at = audioTracks[0];
        for (id descObj in at.formatDescriptions) {
            CMFormatDescriptionRef desc = (__bridge CMFormatDescriptionRef)descObj;
            FourCharCode sub = CMFormatDescriptionGetMediaSubType(desc);
            if (sub == kAudioFormatMPEG4AAC) {
                strlcpy(out->audio_codec, "aac", sizeof(out->audio_codec));
            } else {
                sf_fourcc_to_cstr(sub, out->audio_codec, sizeof(out->audio_codec));
            }

            NSDictionary *atoms = (__bridge NSDictionary *)CMFormatDescriptionGetExtension(
                desc, kCMFormatDescriptionExtension_SampleDescriptionExtensionAtoms);
            if (atoms && atoms[@"dec3"] != nil) {
                id dec3Obj = atoms[@"dec3"];
                NSData *dec3 = nil;
                if ([dec3Obj isKindOfClass:[NSData class]]) {
                    dec3 = (NSData *)dec3Obj;
                } else if ([dec3Obj isKindOfClass:[NSArray class]] && [(NSArray *)dec3Obj count] > 0) {
                    id first = [(NSArray *)dec3Obj objectAtIndex:0];
                    if ([first isKindOfClass:[NSData class]]) dec3 = (NSData *)first;
                }
                if (sf_dec3_has_atmos(dec3)) {
                    out->dolby_atmos = true;
                }
            } else if (sf_verbatim_entry_has_dec3_atmos(desc)) {
                out->dolby_atmos = true;
            }
            break;
        }
    }
}

static bool sf_copy_cvpixelbuffer_rgba(CVPixelBufferRef pb, uint32_t *out_w, uint32_t *out_h,
                                       uint8_t **out_rgba, size_t *out_len) {
    if (!pb) return false;
    CVPixelBufferLockBaseAddress(pb, kCVPixelBufferLock_ReadOnly);
    size_t w = CVPixelBufferGetWidth(pb);
    size_t h = CVPixelBufferGetHeight(pb);
    size_t bpr = CVPixelBufferGetBytesPerRow(pb);
    const uint8_t *base = (const uint8_t *)CVPixelBufferGetBaseAddress(pb);

    bool ok = false;
    if (base && w > 0 && h > 0 && bpr >= w * 4) {
        size_t total = w * h * 4;
        uint8_t *rgba = (uint8_t *)malloc(total);
        if (rgba) {
            for (size_t y = 0; y < h; y++) {
                const uint8_t *src = base + y * bpr;
                uint8_t *dst = rgba + y * w * 4;
                for (size_t x = 0; x < w; x++) {
                    dst[x * 4 + 0] = src[x * 4 + 2];
                    dst[x * 4 + 1] = src[x * 4 + 1];
                    dst[x * 4 + 2] = src[x * 4 + 0];
                    dst[x * 4 + 3] = src[x * 4 + 3];
                }
            }
            *out_w = (uint32_t)w;
            *out_h = (uint32_t)h;
            *out_rgba = rgba;
            *out_len = total;
            ok = true;
        }
    }

    CVPixelBufferUnlockBaseAddress(pb, kCVPixelBufferLock_ReadOnly);
    return ok;
}

void sf_avf_probe_capabilities(SfCodecCaps *out) {
    if (!out) return;
    memset(out, 0, sizeof(*out));

    @autoreleasepool {
        if (@available(macOS 11.0, *)) {
            VTRegisterSupplementalVideoDecoderIfAvailable(kCMVideoCodecType_VP9);
        }

        bool hw_h264 = VTIsHardwareDecodeSupported(kCMVideoCodecType_H264);
        bool hw_hevc = VTIsHardwareDecodeSupported(kCMVideoCodecType_HEVC);
        bool hw_av1 = VTIsHardwareDecodeSupported(kCMVideoCodecType_AV1);
        bool hw_vp9 = VTIsHardwareDecodeSupported(kCMVideoCodecType_VP9);
        bool hw_dvh1 = VTIsHardwareDecodeSupported(kCMVideoCodecType_DolbyVisionHEVC);

        bool avf_h264 = [AVURLAsset isPlayableExtendedMIMEType:@"video/mp4; codecs=\"avc1.42E01E\""];
        bool avf_hevc = [AVURLAsset isPlayableExtendedMIMEType:@"video/mp4; codecs=\"hvc1.1.6.L93.B0\""];
        bool avf_hdr10 = [AVURLAsset isPlayableExtendedMIMEType:@"video/mp4; codecs=\"hvc1.2.4.L120.B0\""];
        bool avf_hlg = [AVURLAsset isPlayableExtendedMIMEType:@"video/mp4; codecs=\"hvc1.2.4.L120.B0\""];
        bool avf_dv = [AVURLAsset isPlayableExtendedMIMEType:@"video/mp4; codecs=\"dvh1.05.06\""];
        bool avf_av1 = [AVURLAsset isPlayableExtendedMIMEType:@"video/mp4; codecs=\"av01.0.04M.08\""];
        bool avf_vp9 = [AVURLAsset isPlayableExtendedMIMEType:@"video/mp4; codecs=\"vp09.00.10.08\""];
        bool avf_ac3 = [AVURLAsset isPlayableExtendedMIMEType:@"audio/mp4; codecs=\"ac-3\""];
        bool avf_eac3 = [AVURLAsset isPlayableExtendedMIMEType:@"audio/mp4; codecs=\"ec-3\""];
        bool hdr_eligible = [AVPlayer eligibleForHDRPlayback];

        bool at_aac = false, at_opus = false, at_flac = false, at_ac3 = false, at_eac3 = false;
        UInt32 propSize = 0;
        if (AudioFormatGetPropertyInfo(kAudioFormatProperty_DecodeFormatIDs, 0, NULL, &propSize) == noErr &&
            propSize >= sizeof(UInt32)) {
            UInt32 *ids = (UInt32 *)malloc(propSize);
            if (ids) {
                if (AudioFormatGetProperty(kAudioFormatProperty_DecodeFormatIDs, 0, NULL, &propSize, ids) == noErr) {
                    UInt32 count = propSize / sizeof(UInt32);
                    for (UInt32 i = 0; i < count; i++) {
                        switch (ids[i]) {
                            case kAudioFormatMPEG4AAC: at_aac = true; break;
                            case kAudioFormatOpus: at_opus = true; break;
                            case kAudioFormatFLAC: at_flac = true; break;
                            case kAudioFormatAC3: at_ac3 = true; break;
                            case kAudioFormatEnhancedAC3: at_eac3 = true; break;
                            default: break;
                        }
                    }
                }
                free(ids);
            }
        }

        out->h264 = hw_h264 || avf_h264;
        out->hevc = hw_hevc || avf_hevc;
        out->av1 = hw_av1 || avf_av1;
        out->vp9 = hw_vp9 || avf_vp9;
        out->aac = at_aac;
        out->opus = at_opus;
        out->flac = at_flac;
        out->ac3 = at_ac3 || avf_ac3;
        out->eac3 = at_eac3 || avf_eac3;
        out->hdr10 = avf_hdr10 && out->hevc;
        out->hlg = avf_hlg && out->hevc;
        out->dolby_vision = avf_dv && (hw_dvh1 || out->hevc);
        out->dolby_atmos = out->eac3;
        out->hdr_display_eligible = hdr_eligible;
        out->hardware_accelerated = hw_h264 || hw_hevc || hw_av1 || hw_vp9;

        NSString *diag = [NSString stringWithFormat:
            @"VideoToolbox HW: H264=%d HEVC=%d AV1=%d VP9=%d DV=%d\n"
            @"AudioToolbox Decode: AAC=%d Opus=%d FLAC=%d AC3=%d EAC3=%d\n"
            @"AVFoundation: HDRDisplay=%d AVF_H264=%d AVF_HEVC=%d AVF_HDR10=%d AVF_DV=%d AVF_AC3=%d AVF_EAC3=%d",
            hw_h264, hw_hevc, hw_av1, hw_vp9, hw_dvh1,
            at_aac, at_opus, at_flac, at_ac3, at_eac3,
            hdr_eligible, avf_h264, avf_hevc, avf_hdr10, avf_dv, avf_ac3, avf_eac3];
        sf_copy_cstr(out->details, sizeof(out->details), diag);
    }
}

int32_t sf_avf_inspect_media(const char *url_or_path, SfTrackInfo *out, char *err_buf, size_t err_len) {
    if (!out) return -1;
    memset(out, 0, sizeof(*out));
    if (err_buf && err_len > 0) err_buf[0] = '\0';

    @autoreleasepool {
        NSURL *url = sf_nsurl_from_cstr(url_or_path);
        if (!url) {
            sf_copy_cstr(err_buf, err_len, @"Invalid media URL or path");
            return -1;
        }
        if ([url isFileURL] && ![[NSFileManager defaultManager] fileExistsAtPath:url.path]) {
            sf_copy_cstr(err_buf, err_len, [NSString stringWithFormat:@"File not found: %@", url.path]);
            return -1;
        }

        AVURLAsset *asset = [AVURLAsset URLAssetWithURL:url
                                                options:@{AVURLAssetPreferPreciseDurationAndTimingKey: @YES}];
        dispatch_semaphore_t sem = dispatch_semaphore_create(0);
        [asset loadValuesAsynchronouslyForKeys:@[@"tracks"] completionHandler:^{
            dispatch_semaphore_signal(sem);
        }];
        dispatch_time_t timeout = dispatch_time(DISPATCH_TIME_NOW, 5 * NSEC_PER_SEC);
        if (dispatch_semaphore_wait(sem, timeout) != 0) {
            [asset cancelLoading];
            sf_copy_cstr(err_buf, err_len, @"Timed out loading media tracks");
            return -1;
        }

        NSError *err = nil;
        AVKeyValueStatus st = [asset statusOfValueForKey:@"tracks" error:&err];
        if (st != AVKeyValueStatusLoaded) {
            sf_copy_cstr(err_buf, err_len, err ? err.localizedDescription : @"Failed to load media tracks");
            return -1;
        }

        sf_inspect_asset(asset, out);
        return 0;
    }
}

@interface SfAvfPlayer : NSObject {
@public
    atomic_bool _pendingPlay;
    atomic_bool _userPaused;
    atomic_bool _ended;
}
@property(nonatomic, strong) AVPlayer *player;
@property(nonatomic, strong) AVPlayerItem *item;
@property(nonatomic, strong) AVPlayerItemVideoOutput *videoOutput;
@property(nonatomic, strong) id endObserver;
@property(nonatomic, assign) bool opened;
@property(nonatomic, assign) bool tracksInspected;
@property(nonatomic, assign) SfTrackInfo cachedTracks;
@property(nonatomic, assign) double openTime;
@property(nonatomic, copy) NSString *asyncError;
// Fallback AVAssetReader when AVPlayerItem main-queue callbacks are starved (e.g. headless CLI/tests)
@property(nonatomic, assign) bool useReaderFallback;
@property(nonatomic, strong) AVAsset *readerAsset;
@property(nonatomic, copy) NSString *tempDownloadPath;
@property(nonatomic, strong) AVAssetReader *reader;
@property(nonatomic, strong) AVAssetReaderTrackOutput *readerOutput;
@property(nonatomic, assign) bool readerPlaying;
@property(nonatomic, assign) double readerBasePos;
@property(nonatomic, assign) double readerPlayStartHost;
@property(nonatomic, assign) double readerDuration;
@end

@implementation SfAvfPlayer

- (void)dealloc {
    [self stop];
}

- (void)clearReader {
    if (self.reader) {
        [self.reader cancelReading];
        self.reader = nil;
    }
    self.readerOutput = nil;
    self.readerAsset = nil;
    if (self.tempDownloadPath) {
        [[NSFileManager defaultManager] removeItemAtPath:self.tempDownloadPath error:nil];
        self.tempDownloadPath = nil;
    }
    self.useReaderFallback = false;
    self.readerPlaying = false;
    self.readerBasePos = 0.0;
    self.readerPlayStartHost = 0.0;
    self.readerDuration = 0.0;
}

- (void)stop {
    [self clearReader];
    if (self.endObserver) {
        [[NSNotificationCenter defaultCenter] removeObserver:self.endObserver];
        self.endObserver = nil;
    }
    if (self.player) {
        [self.player pause];
        [self.player replaceCurrentItemWithPlayerItem:nil];
        self.player = nil;
    }
    if (self.item && self.videoOutput) {
        [self.item removeOutput:self.videoOutput];
    }
    self.videoOutput = nil;
    self.item = nil;
    self.opened = false;
    atomic_store(&_pendingPlay, false);
    atomic_store(&_userPaused, false);
    atomic_store(&_ended, false);
    self.tracksInspected = false;
    self.asyncError = nil;
    memset(&_cachedTracks, 0, sizeof(_cachedTracks));
}

- (bool)setupReaderAtTime:(double)startSecs error:(NSString **)outErr {
    if (self.reader) {
        [self.reader cancelReading];
        self.reader = nil;
        self.readerOutput = nil;
    }
    AVAsset *asset = self.readerAsset ?: self.item.asset;
    if (!asset) {
        if (outErr) *outErr = @"Missing media asset";
        return false;
    }

#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
    NSArray<AVAssetTrack *> *vtracks = [asset tracksWithMediaType:AVMediaTypeVideo];
#pragma clang diagnostic pop
    if (vtracks.count == 0) {
        if (outErr) *outErr = @"Media contains no playable video track";
        return false;
    }

    NSError *err = nil;
    AVAssetReader *r = [[AVAssetReader alloc] initWithAsset:asset error:&err];
    if (!r) {
        if (outErr) *outErr = err ? err.localizedDescription : @"Failed to create AVAssetReader";
        return false;
    }
    if (startSecs > 0.0) {
        r.timeRange = CMTimeRangeMake(CMTimeMakeWithSeconds(startSecs, 600), kCMTimePositiveInfinity);
    }

    NSDictionary *attrs = @{
        (id)kCVPixelBufferPixelFormatTypeKey: @(kCVPixelFormatType_32BGRA),
    };
    AVAssetReaderTrackOutput *out = [AVAssetReaderTrackOutput assetReaderTrackOutputWithTrack:vtracks[0]
                                                                               outputSettings:attrs];
    out.alwaysCopiesSampleData = NO;
    if (![r canAddOutput:out]) {
        if (outErr) *outErr = @"Cannot add video output to AVAssetReader";
        return false;
    }
    [r addOutput:out];
    if (![r startReading]) {
        if (outErr) *outErr = r.error ? r.error.localizedDescription : @"AVAssetReader failed to start";
        return false;
    }

    self.reader = r;
    self.readerOutput = out;
    return true;
}

- (AVAsset *)downloadHttpAsset:(NSURL *)url error:(NSString **)outErr {
    NSURLSessionConfiguration *cfg = [NSURLSessionConfiguration ephemeralSessionConfiguration];
    cfg.timeoutIntervalForRequest = 4.0;
    cfg.timeoutIntervalForResource = 5.0;
    NSURLSession *sess = [NSURLSession sessionWithConfiguration:cfg];

    __block NSData *respData = nil;
    __block NSURLResponse *respObj = nil;
    __block NSError *respErr = nil;
    dispatch_semaphore_t sem = dispatch_semaphore_create(0);

    NSURLSessionDataTask *task = [sess dataTaskWithURL:url
                                     completionHandler:^(NSData *data, NSURLResponse *response, NSError *error) {
                                         respData = data;
                                         respObj = response;
                                         respErr = error;
                                         dispatch_semaphore_signal(sem);
                                     }];
    [task resume];
    dispatch_time_t timeout = dispatch_time(DISPATCH_TIME_NOW, 5 * NSEC_PER_SEC);
    if (dispatch_semaphore_wait(sem, timeout) != 0) {
        [task cancel];
        [sess invalidateAndCancel];
        if (outErr) *outErr = @"Timed out downloading HTTP media";
        return nil;
    }
    [sess finishTasksAndInvalidate];

    if (respErr) {
        if (outErr) *outErr = respErr.localizedDescription;
        return nil;
    }
    if ([respObj isKindOfClass:[NSHTTPURLResponse class]]) {
        NSInteger code = ((NSHTTPURLResponse *)respObj).statusCode;
        if (code >= 400) {
            if (outErr) *outErr = [NSString stringWithFormat:@"HTTP %ld", (long)code];
            return nil;
        }
    }
    if (!respData || respData.length == 0) {
        if (outErr) *outErr = @"Empty HTTP media response";
        return nil;
    }

    NSString *tmpName = [NSString stringWithFormat:@"streamfast_avf_%@.mp4", [NSUUID UUID].UUIDString];
    NSString *tmpPath = [NSTemporaryDirectory() stringByAppendingPathComponent:tmpName];
    NSError *writeErr = nil;
    if (![respData writeToFile:tmpPath options:NSDataWritingAtomic error:&writeErr]) {
        if (outErr) *outErr = writeErr ? writeErr.localizedDescription : @"Failed writing temp media";
        return nil;
    }
    self.tempDownloadPath = tmpPath;

    AVURLAsset *dlAsset = [AVURLAsset URLAssetWithURL:[NSURL fileURLWithPath:tmpPath]
                                              options:@{AVURLAssetPreferPreciseDurationAndTimingKey: @YES}];
    dispatch_semaphore_t tsem = dispatch_semaphore_create(0);
    [dlAsset loadValuesAsynchronouslyForKeys:@[@"tracks", @"duration"] completionHandler:^{
        dispatch_semaphore_signal(tsem);
    }];
    if (dispatch_semaphore_wait(tsem, dispatch_time(DISPATCH_TIME_NOW, 5 * NSEC_PER_SEC)) != 0) {
        [dlAsset cancelLoading];
        if (outErr) *outErr = @"Timed out loading downloaded media tracks";
        return nil;
    }
    NSError *trackErr = nil;
    if ([dlAsset statusOfValueForKey:@"tracks" error:&trackErr] != AVKeyValueStatusLoaded) {
        if (outErr) *outErr = trackErr ? trackErr.localizedDescription : @"Failed to load downloaded media";
        return nil;
    }
    return dlAsset;
}

- (double)currentReaderPosition {
    if (!self.readerPlaying) return self.readerBasePos;
    double elapsed = CFAbsoluteTimeGetCurrent() - self.readerPlayStartHost;
    if (elapsed < 0.0) elapsed = 0.0;
    double pos = self.readerBasePos + elapsed;
    if (self.readerDuration > 0.0 && pos >= self.readerDuration) {
        pos = self.readerDuration;
        self.readerBasePos = pos;
        self.readerPlaying = false;
        atomic_store(&_ended, true);
        atomic_store(&_pendingPlay, false);
    }
    return pos;
}

- (bool)openUrlOrPath:(const char *)urlOrPath error:(char *)errBuf errorLen:(size_t)errLen {
    [self stop];

    NSURL *url = sf_nsurl_from_cstr(urlOrPath);
    if (!url) {
        sf_copy_cstr(errBuf, errLen, @"Invalid media URL or path");
        return false;
    }
    if ([url isFileURL] && ![[NSFileManager defaultManager] fileExistsAtPath:url.path]) {
        sf_copy_cstr(errBuf, errLen, [NSString stringWithFormat:@"File not found: %@", url.path]);
        return false;
    }

    AVURLAsset *asset = [AVURLAsset URLAssetWithURL:url
                                            options:@{AVURLAssetPreferPreciseDurationAndTimingKey: @YES}];
    [asset loadValuesAsynchronouslyForKeys:@[@"tracks", @"duration", @"playable"] completionHandler:nil];

    AVPlayerItem *item = [AVPlayerItem playerItemWithAsset:asset];
    NSDictionary *attrs = @{
        (id)kCVPixelBufferPixelFormatTypeKey: @(kCVPixelFormatType_32BGRA),
    };
    AVPlayerItemVideoOutput *output = [[AVPlayerItemVideoOutput alloc] initWithPixelBufferAttributes:attrs];
    [item addOutput:output];

    AVPlayer *player = [AVPlayer playerWithPlayerItem:item];
    player.actionAtItemEnd = AVPlayerActionAtItemEndPause;

    __weak SfAvfPlayer *weakSelf = self;
    self.endObserver = [[NSNotificationCenter defaultCenter]
        addObserverForName:AVPlayerItemDidPlayToEndTimeNotification
                    object:item
                     queue:nil
                usingBlock:^(NSNotification * _Nonnull note) {
                    (void)note;
                    SfAvfPlayer *strong = weakSelf;
                    if (strong) {
                        atomic_store(&strong->_ended, true);
                        atomic_store(&strong->_pendingPlay, false);
                    }
                }];

    self.item = item;
    self.videoOutput = output;
    self.player = player;
    self.opened = true;
    self.openTime = CFAbsoluteTimeGetCurrent();
    return true;
}

- (void)drivePlaybackIfReady {
    if (!self.opened || !self.item || !self.player || self.asyncError) return;

    if (self.item.status == AVPlayerItemStatusReadyToPlay) {
        if (self.useReaderFallback) {
            [self clearReader];
        }
        if (!self.tracksInspected) {
            sf_inspect_asset(self.item.asset, &_cachedTracks);
            self.tracksInspected = true;
        }
        if (atomic_load(&_pendingPlay) && !atomic_load(&_userPaused) && !atomic_load(&_ended) &&
            self.player.rate == 0.0f) {
            [self.player play];
        }
        return;
    }

    if (self.item.status == AVPlayerItemStatusUnknown && !self.useReaderFallback) {
        AVAsset *asset = self.item.asset;
        NSError *trackErr = nil;
        AVKeyValueStatus ts = [asset statusOfValueForKey:@"tracks" error:&trackErr];
        if (ts == AVKeyValueStatusFailed) {
            self.asyncError = trackErr ? trackErr.localizedDescription : @"Failed to load media tracks";
            return;
        }

        if (ts == AVKeyValueStatusLoaded && (CFAbsoluteTimeGetCurrent() - self.openTime) >= 0.35) {
            BOOL isFileUrl = [asset isKindOfClass:[AVURLAsset class]] && [((AVURLAsset *)asset).URL isFileURL];
            AVAsset *targetAsset = asset;
            if (!isFileUrl) {
                NSURL *httpUrl = [asset isKindOfClass:[AVURLAsset class]] ? ((AVURLAsset *)asset).URL : nil;
                if (!httpUrl) {
                    self.asyncError = @"Invalid media asset URL";
                    return;
                }
                NSString *dlErr = nil;
                targetAsset = [self downloadHttpAsset:httpUrl error:&dlErr];
                if (!targetAsset) {
                    self.asyncError = dlErr ?: @"Failed to load HTTP media";
                    return;
                }
            }

            self.readerAsset = targetAsset;
            if (!self.tracksInspected) {
                sf_inspect_asset(targetAsset, &_cachedTracks);
                self.tracksInspected = true;
            }
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
            CMTime dur = targetAsset.duration;
#pragma clang diagnostic pop
            double dur_s = (CMTIME_IS_NUMERIC(dur) && !CMTIME_IS_INDEFINITE(dur)) ? CMTimeGetSeconds(dur) : 0.0;
            if (isnan(dur_s) || dur_s < 0.0) dur_s = 0.0;
            self.readerDuration = dur_s;

            NSString *readerErr = nil;
            if ([self setupReaderAtTime:0.0 error:&readerErr]) {
                self.useReaderFallback = true;
                self.readerBasePos = 0.0;
                if (atomic_load(&_pendingPlay) && !atomic_load(&_userPaused) && !atomic_load(&_ended)) {
                    self.readerPlaying = true;
                    self.readerPlayStartHost = CFAbsoluteTimeGetCurrent();
                }
            } else {
                [self clearReader];
                self.asyncError = readerErr ?: @"Failed to initialize media reader";
            }
        }
    }
}

@end

void *sf_avf_create(void) {
    @autoreleasepool {
        SfAvfPlayer *p = [[SfAvfPlayer alloc] init];
        return (void *)CFBridgingRetain(p);
    }
}

void sf_avf_destroy(void *ptr) {
    if (!ptr) return;
    @autoreleasepool {
        SfAvfPlayer *p = (SfAvfPlayer *)CFBridgingRelease(ptr);
        [p stop];
    }
}

int32_t sf_avf_open(void *ptr, const char *url_or_path, char *err_buf, size_t err_len) {
    if (!ptr) return -1;
    @autoreleasepool {
        SfAvfPlayer *p = (__bridge SfAvfPlayer *)ptr;
        return [p openUrlOrPath:url_or_path error:err_buf errorLen:err_len] ? 0 : -1;
    }
}

int32_t sf_avf_play(void *ptr, char *err_buf, size_t err_len) {
    if (!ptr) return -1;
    @autoreleasepool {
        SfAvfPlayer *p = (__bridge SfAvfPlayer *)ptr;
        if (!p.opened || !p.player || !p.item) {
            sf_copy_cstr(err_buf, err_len, @"No media opened");
            return -1;
        }
        if (p.asyncError) {
            sf_copy_cstr(err_buf, err_len, p.asyncError);
            return -1;
        }
        if (p.item.status == AVPlayerItemStatusFailed) {
            sf_copy_cstr(err_buf, err_len, p.item.error ? p.item.error.localizedDescription : @"Playback failed");
            return -1;
        }
        if (atomic_load(&p->_ended)) {
            atomic_store(&p->_ended, false);
            if (p.useReaderFallback) {
                p.readerBasePos = 0.0;
                [p setupReaderAtTime:0.0 error:nil];
            } else {
                [p.player seekToTime:kCMTimeZero toleranceBefore:kCMTimeZero toleranceAfter:kCMTimeZero];
            }
        }
        atomic_store(&p->_pendingPlay, true);
        atomic_store(&p->_userPaused, false);
        if (p.useReaderFallback) {
            p.readerPlaying = true;
            p.readerPlayStartHost = CFAbsoluteTimeGetCurrent();
        } else {
            [p.player play];
        }
        [p drivePlaybackIfReady];
        return 0;
    }
}

int32_t sf_avf_pause(void *ptr, char *err_buf, size_t err_len) {
    if (!ptr) return -1;
    @autoreleasepool {
        SfAvfPlayer *p = (__bridge SfAvfPlayer *)ptr;
        if (!p.opened || !p.player) {
            sf_copy_cstr(err_buf, err_len, @"No media opened");
            return -1;
        }
        atomic_store(&p->_pendingPlay, false);
        atomic_store(&p->_userPaused, true);
        if (p.useReaderFallback) {
            p.readerBasePos = [p currentReaderPosition];
            p.readerPlaying = false;
        } else {
            [p.player pause];
        }
        return 0;
    }
}

int32_t sf_avf_seek(void *ptr, double position_secs, char *err_buf, size_t err_len) {
    if (!ptr) return -1;
    @autoreleasepool {
        if (isnan(position_secs) || isinf(position_secs)) {
            sf_copy_cstr(err_buf, err_len, @"Seek position must be finite");
            return -1;
        }
        SfAvfPlayer *p = (__bridge SfAvfPlayer *)ptr;
        if (!p.opened || !p.player) {
            sf_copy_cstr(err_buf, err_len, @"No media opened");
            return -1;
        }
        double clamped = position_secs < 0.0 ? 0.0 : position_secs;
        atomic_store(&p->_ended, false);
        if (p.useReaderFallback) {
            if (p.readerDuration > 0.0 && clamped > p.readerDuration) {
                clamped = p.readerDuration;
            }
            p.readerBasePos = clamped;
            p.readerPlayStartHost = CFAbsoluteTimeGetCurrent();
            NSString *seekErr = nil;
            if (![p setupReaderAtTime:clamped error:&seekErr]) {
                p.asyncError = seekErr ?: @"Seek failed";
                sf_copy_cstr(err_buf, err_len, p.asyncError);
                return -1;
            }
        } else {
            CMTime target = CMTimeMakeWithSeconds(clamped, 600);
            [p.player seekToTime:target toleranceBefore:kCMTimeZero toleranceAfter:kCMTimeZero];
        }
        [p drivePlaybackIfReady];
        return 0;
    }
}

void sf_avf_stop(void *ptr) {
    if (!ptr) return;
    @autoreleasepool {
        SfAvfPlayer *p = (__bridge SfAvfPlayer *)ptr;
        [p stop];
    }
}

void sf_avf_status(void *ptr, SfPlayerStatus *out) {
    if (!out) return;
    memset(out, 0, sizeof(*out));
    if (!ptr) return;
    @autoreleasepool {
        SfAvfPlayer *p = (__bridge SfAvfPlayer *)ptr;
        if (!p.opened || !p.item || !p.player) {
            out->state = 0; // Idle
            return;
        }
        AVPlayerItemStatus st = p.item.status;
        if (st == AVPlayerItemStatusFailed) {
            out->state = 5; // Error
            sf_copy_cstr(out->error_msg, sizeof(out->error_msg),
                         p.item.error ? p.item.error.localizedDescription : @"AVPlayerItem failed");
            return;
        }

        [p drivePlaybackIfReady];

        if (p.asyncError) {
            out->state = 5; // Error
            sf_copy_cstr(out->error_msg, sizeof(out->error_msg), p.asyncError);
            return;
        }

        if (p.useReaderFallback) {
            if (p.reader && p.reader.status == AVAssetReaderStatusFailed) {
                p.asyncError = p.reader.error ? p.reader.error.localizedDescription : @"AVAssetReader failed";
                out->state = 5;
                sf_copy_cstr(out->error_msg, sizeof(out->error_msg), p.asyncError);
                return;
            }
            out->tracks = p.cachedTracks;
            out->position_secs = [p currentReaderPosition];
            out->duration_secs = p.readerDuration;
            if (atomic_load(&p->_ended)) {
                out->state = 4;
            } else if (p.readerPlaying && !atomic_load(&p->_userPaused)) {
                out->state = 2;
            } else {
                out->state = 3;
            }
            return;
        }

        if (st == AVPlayerItemStatusUnknown) {
            out->state = 1; // Loading
            return;
        }

        out->tracks = p.cachedTracks;

        CMTime cur = [p.player currentTime];
        CMTime dur = [p.item duration];
        double pos_s = CMTIME_IS_NUMERIC(cur) ? CMTimeGetSeconds(cur) : 0.0;
        double dur_s = (CMTIME_IS_NUMERIC(dur) && !CMTIME_IS_INDEFINITE(dur)) ? CMTimeGetSeconds(dur) : 0.0;
        if (isnan(pos_s) || pos_s < 0.0) pos_s = 0.0;
        if (isnan(dur_s) || dur_s < 0.0) dur_s = 0.0;
        out->position_secs = pos_s;
        out->duration_secs = dur_s;

        bool is_ended = atomic_load(&p->_ended);
        bool is_user_paused = atomic_load(&p->_userPaused);
        bool is_pending_play = atomic_load(&p->_pendingPlay);

        if (is_ended || (dur_s > 0.0 && pos_s >= dur_s - 0.005 && p.player.rate == 0.0f && !is_user_paused)) {
            atomic_store(&p->_ended, true);
            atomic_store(&p->_pendingPlay, false);
            out->state = 4; // Ended
        } else if (p.player.rate > 0.0f || (is_pending_play && !is_user_paused)) {
            out->state = 2; // Playing
        } else {
            out->state = 3; // Paused
        }
    }
}

bool sf_avf_poll_frame(void *ptr, uint32_t *out_w, uint32_t *out_h, uint8_t **out_rgba, size_t *out_len) {
    if (!ptr || !out_w || !out_h || !out_rgba || !out_len) return false;
    *out_w = 0;
    *out_h = 0;
    *out_rgba = NULL;
    *out_len = 0;

    @autoreleasepool {
        SfAvfPlayer *p = (__bridge SfAvfPlayer *)ptr;
        if (!p.opened || !p.item || p.asyncError) return false;
        [p drivePlaybackIfReady];
        if (p.asyncError) return false;

        if (p.useReaderFallback) {
            if (!p.readerOutput || !p.reader) return false;
            if (p.reader.status == AVAssetReaderStatusFailed) {
                p.asyncError = p.reader.error ? p.reader.error.localizedDescription : @"AVAssetReader failed";
                return false;
            }
            if (p.reader.status != AVAssetReaderStatusReading) return false;
            double targetPts = [p currentReaderPosition];
            CMSampleBufferRef chosen = NULL;
            while (true) {
                CMSampleBufferRef sb = [p.readerOutput copyNextSampleBuffer];
                if (!sb) break;
                CMTime ptsTime = CMSampleBufferGetPresentationTimeStamp(sb);
                double pts = CMTIME_IS_NUMERIC(ptsTime) ? CMTimeGetSeconds(ptsTime) : 0.0;
                if (chosen) CFRelease(chosen);
                chosen = sb;
                if (pts >= targetPts) break;
            }
            if (!chosen) return false;
            CVImageBufferRef pb = CMSampleBufferGetImageBuffer(chosen);
            bool ok = sf_copy_cvpixelbuffer_rgba(pb, out_w, out_h, out_rgba, out_len);
            CFRelease(chosen);
            return ok;
        }

        if (!p.videoOutput || p.item.status != AVPlayerItemStatusReadyToPlay) {
            return false;
        }

        CMTime t = [p.videoOutput itemTimeForMachAbsoluteTime:(int64_t)mach_absolute_time()];
        if (!CMTIME_IS_VALID(t) || ![p.videoOutput hasNewPixelBufferForItemTime:t]) {
            t = [p.item currentTime];
        }
        if (!CMTIME_IS_VALID(t) || ![p.videoOutput hasNewPixelBufferForItemTime:t]) {
            return false;
        }

        CVPixelBufferRef pb = [p.videoOutput copyPixelBufferForItemTime:t itemTimeForDisplay:NULL];
        if (!pb) return false;

        bool ok = sf_copy_cvpixelbuffer_rgba(pb, out_w, out_h, out_rgba, out_len);
        CVPixelBufferRelease(pb);
        return ok;
    }
}

void sf_avf_free_buffer(void *ptr) {
    free(ptr);
}
