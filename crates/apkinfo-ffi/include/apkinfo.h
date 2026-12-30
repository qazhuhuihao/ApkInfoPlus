#ifndef APKINFO_FFI_H
#define APKINFO_FFI_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

enum {
    APK_OK = 0,
    APK_INVALID_ARGUMENT = 1,
    APK_LOAD_FAILED = 2,
    APK_INTERNAL_ERROR = 3
};

enum {
    APK_ICON_NONE = 0,
    APK_ICON_ENCODED = 1, /* PNG, JPEG or WebP, original file bytes */
    APK_ICON_RGBA8 = 2   /* straight alpha, top row first, stride = width * 4 */
};

typedef struct {
    const uint8_t *data;
    size_t length;
} ApkBuffer;

typedef struct {
    int32_t status;
    ApkBuffer metadata; /* UTF-8 JSON without a trailing NUL; empty for thumbnails */
    ApkBuffer icon;
    uint32_t format;
    uint32_t width;  /* only present for APK_ICON_RGBA8 */
    uint32_t height;
} ApkResult;

/* path and optional locale are NUL-terminated UTF-8. pixel_size is 1..1024.
 * A valid APK without a usable icon returns APK_OK and APK_ICON_NONE.
 * Each call transfers one owned result. Treat the fields as read-only, copy
 * any bytes you need, then release the original result, never a shallow copy.
 * Calls are independent. Input pointers are never retained. */
ApkResult apk_preview(const char *path, const char *locale, uint32_t pixel_size);
ApkResult apk_thumbnail(const char *path, uint32_t pixel_size);

/* Clears the result in place. NULL and an already cleared result are safe. */
void apk_result_free(ApkResult *result);

#ifdef __cplusplus
}
#endif
#endif
