#!/usr/bin/env python3
"""Writes link stubs for the Mac libraries we use: their install names and the names we need of each, no Apple files. usage: stubs.py <folder>

Each name stands under the library that Apple's documentation gives for it, so macOS goes straight there at every start. Without that it would
look for each of them in several hundred libraries. A name that is missing here stops the build, and the linker says which one it is.
"""
import os
import sys
root = sys.argv[1]
FRAMEWORKS = dict.fromkeys('ImageIO CoreFoundation CoreGraphics QuartzCore CoreText IOSurface CoreVideo CoreImage CoreData CloudKit Security '
                           'JavaScriptCore WebKit Quartz UserNotifications UniformTypeIdentifiers Carbon Metal IOKit Network ServiceManagement'.split(), 'A')
FRAMEWORKS.update(AppKit='C', Foundation='C')
libs = {'usr/lib/libSystem.tbd': '/usr/lib/libSystem.B.dylib', 'usr/lib/libobjc.tbd': '/usr/lib/libobjc.A.dylib',
        'usr/lib/libiconv.tbd': '/usr/lib/libiconv.2.dylib', 'usr/lib/libc++.tbd': '/usr/lib/libc++.1.dylib',
        'usr/lib/libsqlite3.tbd': '/usr/lib/libsqlite3.dylib', 'usr/lib/libresolv.tbd': '/usr/lib/libresolv.9.dylib'}
SYMBOLS = {
    'AppKit': '''
        _NSAccessibilityPostNotificationWithUserInfo _NSAppearanceNameAqua _NSAppearanceNameDarkAqua _NSApplicationDidHideNotification
        _NSApplicationDidUnhideNotification _NSAttachmentAttributeName _NSDocFormatTextDocumentType _NSDocumentTypeDocumentOption _NSFontAttributeName _NSFontWeightBold _NSFontWeightRegular
        _NSFontWeightSemibold _NSForegroundColorAttributeName _NSLinkAttributeName _NSParagraphStyleAttributeName _NSPasteboardTypeFileURL
        _NSPasteboardTypePNG _NSPasteboardTypeString _NSPasteboardTypeTIFF _NSPrintJobSavingURL _NSPrintSaveJob
        _NSSplitViewDidResizeSubviewsNotification _NSStrikethroughStyleAttributeName _NSSystemColorsDidChangeNotification
        _NSTextContentTypePassword _NSTextContentTypeUsername _NSToolbarFlexibleSpaceItemIdentifier _NSToolbarSidebarTrackingSeparatorItemIdentifier _NSToolbarSpaceItemIdentifier
        _NSToolbarToggleSidebarItemIdentifier _NSUnderlineStyleAttributeName _NSViewBoundsDidChangeNotification
        _NSViewFrameDidChangeNotification _NSWindowDidBecomeKeyNotification _NSWindowDidBecomeMainNotification
        _NSWindowDidChangeOcclusionStateNotification _NSWindowDidDeminiaturizeNotification _NSWindowDidMiniaturizeNotification
        _NSWindowDidResignKeyNotification _NSWindowDidResignMainNotification _NSWindowWillCloseNotification''',
    'CoreFoundation': '''
        _CFDataGetBytePtr _CFDataGetLength _CFArrayCreate _CFAttributedStringCreate _CFDataCreate _CFDictionaryCreate _CFEqual _CFLocaleCreate _CFNumberCreate _CFRelease _CFRetain
        _CFStringCreateWithBytes _CFStringCreateWithBytesNoCopy _CFStringGetHyphenationLocationBeforeIndex _CFStringIsHyphenationAvailableForLocale
        _kCFAllocatorNull _kCFBooleanTrue _kCFTypeDictionaryKeyCallBacks _kCFTypeDictionaryValueCallBacks''',
    'CoreGraphics': '''
        _CGBitmapContextCreate _CGBitmapContextCreateImage _CGColorCreateSRGB _CGColorSpaceCopyPropertyList _CGColorSpaceCreateDeviceGray
        _CGColorSpaceCreateDeviceRGB _CGColorSpaceCreateWithName _CGContextAddArc _CGContextBeginPath _CGContextAddArcToPoint _CGContextAddCurveToPoint _CGContextAddEllipseInRect
        _CGContextAddLineToPoint _CGContextAddPath
        _CGContextClip _CGContextClipToMask _CGContextClipToRect _CGContextClosePath _CGContextConcatCTM _CGContextDrawImage
        _CGContextDrawLinearGradient _CGContextDrawTiledImage _CGContextEOClip _CGContextEOFillPath _CGContextFillEllipseInRect _CGContextFillPath _CGContextFillRect
        _CGContextGetCTM _CGContextMoveToPoint _CGContextRestoreGState _CGContextSaveGState _CGContextScaleCTM
        _CGContextSetFillColorWithColor _CGContextSetInterpolationQuality _CGContextSetLineDash _CGContextSetLineWidth _CGContextSetRGBFillColor
        _CGContextSetRGBStrokeColor _CGContextSetShadowWithColor _CGContextSetStrokeColorWithColor _CGContextSetTextMatrix
        _CGContextSetTextPosition _CGContextStrokePath _CGContextTranslateCTM _CGGradientCreateWithColorComponents _CGImageGetHeight
        _CGImageIsMask _CGImageGetDecode _CGImageGetDataProvider _CGImageGetBytesPerRow _CGImageGetBitsPerComponent _CGImageGetBitsPerPixel _CGImageGetColorSpace _CGImageGetBitmapInfo _CGImageGetShouldInterpolate _CGImageGetRenderingIntent _CGImageCreate _CGDataProviderCopyData _CGDataProviderCreateWithData _CGImageGetWidth _CGPathAddCurveToPoint _CGPathApply _CGPathAddLineToPoint _CGPathAddQuadCurveToPoint _CGPathCloseSubpath _CGPathCreateMutable
        _CGPathCreateWithRoundedRect _CGPathMoveToPoint _kCGColorSpaceSRGB''',
    'CoreText': '''
        _CTFontCreateCopyWithSymbolicTraits _CTFontCreatePathForGlyph _CTFontGetGlyphsForCharacters _CTFontCreateUIFontForLanguage _CTFontCreateWithName _CTFontGetAscent _CTFontGetDescent
        _CTFontGetLeading _CTFontGetXHeight _CTLineCreateTruncatedLine _CTLineCreateWithAttributedString _CTLineDraw
        _CTLineGetOffsetForStringIndex _CTLineGetStringIndexForPosition _CTLineGetStringRange _CTLineGetTypographicBounds
        _CTTypesetterCreateLine _CTTypesetterCreateWithAttributedString _CTTypesetterSuggestLineBreak _kCTFontAttributeName
        _kCTForegroundColorFromContextAttributeName _kCTKernAttributeName''',
    'Foundation': '''
        _NSPointInRect _NSRunLoopCommonModes''',
    'IOSurface': '''
        _IOSurfaceCreate _IOSurfaceGetBaseAddress _IOSurfaceGetBytesPerRow _IOSurfaceLock _IOSurfaceSetValue _IOSurfaceUnlock
        _kIOSurfaceBytesPerElement _kIOSurfaceColorSpace _kIOSurfaceHeight _kIOSurfacePixelFormat _kIOSurfaceWidth''',
    'ImageIO': '''
        _CGImageSourceCreateImageAtIndex _CGImageSourceCreateThumbnailAtIndex _CGImageSourceCreateWithData _CGImageSourceGetCount
        _kCGImageSourceCreateThumbnailFromImageAlways _kCGImageSourceCreateThumbnailWithTransform _kCGImageSourceShouldCacheImmediately
        _kCGImageSourceThumbnailMaxPixelSize''',
    'Network': '''
        _nw_path_get_status _nw_path_is_constrained _nw_path_is_expensive _nw_path_monitor_create _nw_path_monitor_set_queue _nw_path_monitor_set_update_handler _nw_path_monitor_start''',
    'Security': '''
        _SecCertificateCreateWithData _SecCodeCheckValidity _SecCodeCopyDesignatedRequirement _SecCodeCopySelf _SecItemAdd _SecItemCopyMatching _SecItemDelete _SecItemUpdate
        _SecKeyCreateWithData _SecKeyVerifySignature _SecPolicyCreateSSL _SecRequirementCreateWithString _SecStaticCodeCheckValidity
        _SecStaticCodeCreateWithPath _SecTrustCreateWithCertificates _SecTrustEvaluateWithError _kSecAttrKeyClass _kSecAttrKeyClassPublic _kSecAttrKeyType _kSecAttrKeyTypeECSECPrimeRandom
        _kSecAttrService _kSecClass _kSecClassGenericPassword _kSecKeyAlgorithmECDSASignatureMessageX962SHA256 _kSecReturnData
        _kSecValueData''',
    'libSystem': '''
        _CCRandomGenerateBytes _CC_SHA256 _DNSServiceProcessResult _DNSServiceQueryRecord _DNSServiceRefDeallocate _DNSServiceRefSockFD __Block_copy __Block_release __NSConcreteStackBlock __NSGetArgc __NSGetArgv __NSGetEnviron
        __NSGetExecutablePath __Unwind_Backtrace __Unwind_GetDataRelBase __Unwind_GetIP __Unwind_GetIPInfo
        __Unwind_GetLanguageSpecificData __Unwind_GetRegionStart __Unwind_GetTextRelBase __Unwind_Resume __Unwind_SetGR __Unwind_SetIP
        ___error ___sincos_stret ___sincosf_stret __dispatch_main_q __dyld_get_image_header __dyld_get_image_name __dyld_get_image_vmaddr_slide
        __dyld_image_count __exit __tlv_atexit __tlv_bootstrap _abort _accept _access _acos _acosf _atan2 _atan2f _bind _bzero _calloc _cbrtf _chdir _chmod _chroot
        _clock_gettime _close _closedir _confstr _connect _cos _cosf _dirfd _dispatch_after_f _dispatch_async_f _dispatch_get_global_queue
        _dispatch_release _dispatch_retain _dispatch_semaphore_create _dispatch_semaphore_signal _dispatch_semaphore_wait _dispatch_sync_f
        _dispatch_time _dlopen _dlsym _dup _dup2 _environ _execvp _exit _exp _expf _fcntl _fdopendir _flock _fmod _fmodf _fork _free
        _freeaddrinfo _fstat _ftruncate _gai_strerror _getaddrinfo _getcwd _getentropy _getenv _getpid _getsockname _getsockopt _hypot _hypotf _ioctl _kill
        _listen _localtime_r _log _lseek _lstat _malloc _malloc_zone_pressure_relief _memcmp _memcpy _memmove _memset _memset_pattern16
        _mkdir _mktime _mmap _mprotect _vm_purgable_control _mach_task_self_ _munmap _nanosleep _open _openat _opendir _pause _pipe _poll _posix_memalign _posix_spawn
        _posix_spawn_file_actions_adddup2 _posix_spawn_file_actions_addinherit_np _posix_spawn_file_actions_destroy
        _posix_spawn_file_actions_init _posix_spawnattr_destroy _posix_spawnattr_init _posix_spawnattr_setflags _posix_spawnattr_setpgroup
        _posix_spawnattr_setsigdefault _posix_spawnp _pow _powf _pread _proc_pid_rusage _proc_pidinfo _pthread_attr_destroy _pthread_attr_init
        _pthread_attr_setstacksize _pthread_create _pthread_detach _pthread_get_stackaddr_np _pthread_get_stacksize_np _pthread_join
        _pthread_main_np _pthread_mutex_destroy _pthread_mutex_init _pthread_mutex_lock _pthread_mutex_trylock _pthread_mutex_unlock
        _pthread_mutexattr_destroy _pthread_mutexattr_init _pthread_mutexattr_settype _pthread_self _pthread_set_qos_class_self_np
        _pthread_setname_np _pthread_threadid_np _pwrite _read _readdir _realloc _recv _rename _renamex_np _sched_yield _send _setgid _setgroups
        _setpgid _setsid _setsockopt _setuid _setxattr _sigaction _sigaddset _sigaltstack _sigemptyset _signal _sinf _socket _socketpair _stat _statvfs
        _strerror_r _strlen _sysconf _sysctlbyname _tan _unlink _unlinkat _waitpid _write _writev''',
    'libobjc': '''
        _class_addIvar _class_addMethod _class_addProtocol _class_getInstanceVariable _class_getName _class_isMetaClass _ivar_getOffset
        _objc_alloc _objc_allocateClassPair _objc_autoreleasePoolPop _objc_autoreleasePoolPush _objc_autoreleaseReturnValue _objc_copyWeak _objc_destroyWeak _objc_getClass _objc_getProtocol
        _objc_initWeak _objc_loadWeakRetained _objc_msgSend _objc_msgSendSuper _objc_registerClassPair _objc_release _objc_retain
        _objc_retainAutoreleasedReturnValue _object_getClass _sel_getName _sel_registerName''',
    'libresolv': '''
        _res_9_query''',
    # Only names that macOS 14 has too. With a newer one, such as `sqlite3_set_clientdata` of SQLite 3.44, the app would not open there.
    'libsqlite3': '''
        _sqlite3_bind_blob64 _sqlite3_bind_int64 _sqlite3_bind_null _sqlite3_bind_parameter_count _sqlite3_bind_text64
        _sqlite3_bind_zeroblob64 _sqlite3_busy_timeout _sqlite3_changes64 _sqlite3_clear_bindings _sqlite3_close _sqlite3_column_blob
        _sqlite3_column_bytes _sqlite3_column_count _sqlite3_column_double _sqlite3_column_int64 _sqlite3_column_name _sqlite3_column_text
        _sqlite3_column_type _sqlite3_db_handle _sqlite3_errcode _sqlite3_errmsg _sqlite3_error_offset _sqlite3_errstr
        _sqlite3_extended_result_codes _sqlite3_finalize _sqlite3_get_autocommit _sqlite3_keyword_check _sqlite3_last_insert_rowid
        _sqlite3_libversion_number _sqlite3_mutex_alloc _sqlite3_mutex_free _sqlite3_open_v2 _sqlite3_prepare_v3 _sqlite3_reset
        _sqlite3_step _sqlite3_threadsafe _sqlite3_total_changes64''',
}
for f, v in FRAMEWORKS.items():
    libs[f'System/Library/Frameworks/{f}.framework/{f}.tbd'] = f'/System/Library/Frameworks/{f}.framework/Versions/{v}/{f}'
for path, name in libs.items():
    p = os.path.join(root, path)
    os.makedirs(os.path.dirname(p), exist_ok=True)
    with open(p, 'w') as out:
        out.write(f"--- !tapi-tbd\ntbd-version: 4\ntargets: [ arm64-macos ]\ninstall-name: '{name}'\ncurrent-version: 1\n")
        ours = SYMBOLS.get(os.path.basename(path).removesuffix('.tbd'), '').split()
        if ours:
            out.write(f"exports:\n  - targets: [ arm64-macos ]\n    symbols: [ {', '.join(ours)} ]\n")
        out.write('...\n')
for alias in ('libc', 'libm'):
    link = os.path.join(root, f'usr/lib/{alias}.tbd')
    if not os.path.lexists(link):
        os.symlink('libSystem.tbd', link)
print(len(libs), 'stubs in', root)
