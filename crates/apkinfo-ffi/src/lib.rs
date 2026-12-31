//! 单 APK 的 C ABI。数据所有权和布局见 include/apkinfo.h。
#![deny(unsafe_op_in_unsafe_fn)]

use apkinfo_core::load::{load_preview, load_thumbnail, IconData, LoadError, PreviewOptions};
use serde_json::json;
use std::ffi::{c_char, CStr};
use std::panic::{catch_unwind, UnwindSafe};
use std::path::Path;
use std::ptr;

const INVALID_ARGUMENT: i32 = 1;
const LOAD_FAILED: i32 = 2;
const INTERNAL_ERROR: i32 = 3;
const ENCODED: u32 = 1;
const RGBA8: u32 = 2;

#[repr(C)]
#[derive(Default)]
pub struct ApkBuffer {
    data: *const u8,
    length: usize,
}

impl From<Vec<u8>> for ApkBuffer {
    fn from(bytes: Vec<u8>) -> Self {
        if bytes.is_empty() {
            return Self::default();
        }
        // C 端不持有 capacity，用相同的切片布局回收内存。
        let length = bytes.len();
        let data = Box::into_raw(bytes.into_boxed_slice()).cast::<u8>();
        Self { data, length }
    }
}

impl Drop for ApkBuffer {
    fn drop(&mut self) {
        if !self.data.is_null() {
            let slice = ptr::slice_from_raw_parts_mut(self.data.cast_mut(), self.length);
            // SAFETY: 来自上面的 Box::into_raw，调用方不得改动字段或释放副本。
            unsafe { drop(Box::from_raw(slice)) };
        }
    }
}

#[repr(C)]
#[derive(Default)]
pub struct ApkResult {
    status: i32,
    metadata: ApkBuffer,
    icon: ApkBuffer,
    format: u32,
    width: u32,
    height: u32,
}

impl ApkResult {
    fn with_icon(icon: Option<IconData>) -> Self {
        let mut result = Self::default();
        match icon {
            Some(IconData::Encoded(bytes)) => {
                result.format = ENCODED;
                result.icon = bytes.into();
            }
            Some(IconData::Rgba(image)) => {
                result.format = RGBA8;
                result.width = image.width;
                result.height = image.height;
                result.icon = image.data.into();
            }
            None => {}
        }
        result
    }
}

fn guarded(f: impl FnOnce() -> Result<ApkResult, i32> + UnwindSafe) -> ApkResult {
    let status = match catch_unwind(f) {
        Ok(Ok(result)) => return result,
        Ok(Err(code)) => code,
        Err(_) => INTERNAL_ERROR,
    };
    ApkResult {
        status,
        ..ApkResult::default()
    }
}

fn load_status(error: LoadError) -> i32 {
    match error {
        // 轻量入口用 Other 表示尺寸及容器类型错误。
        LoadError::Other(_) => INVALID_ARGUMENT,
        _ => LOAD_FAILED,
    }
}

// 仅在闭包内借用调用方的路径，不让 C 字符串的生命周期逃逸。
unsafe fn with_path(
    path: *const c_char,
    parse: impl FnOnce(&Path) -> Result<ApkResult, i32> + UnwindSafe,
) -> ApkResult {
    guarded(|| {
        if path.is_null() {
            return Err(INVALID_ARGUMENT);
        }
        // SAFETY: 两个导出函数都要求路径在本次调用期间有效且以 NUL 结尾。
        let path = unsafe { CStr::from_ptr(path) }
            .to_str()
            .map_err(|_| INVALID_ARGUMENT)?;
        if path.is_empty() {
            return Err(INVALID_ARGUMENT);
        }
        parse(Path::new(path))
    })
}

/// 获取基础信息和可选图标。用 apk_result_free 释放结果。
///
/// # Safety
/// path 与非空的 locale 必须指向调用期间可读的 NUL 结尾字符串。
#[no_mangle]
pub unsafe extern "C" fn apk_preview(
    path: *const c_char,
    locale: *const c_char,
    pixel_size: u32,
) -> ApkResult {
    let parse = |path: &Path| {
        let locale = if locale.is_null() {
            None
        } else {
            // SAFETY: 非空的 locale 由调用方提供，且仅借用至 load_preview 返回。
            Some(
                unsafe { CStr::from_ptr(locale) }
                    .to_str()
                    .map_err(|_| INVALID_ARGUMENT)?,
            )
        };
        let info = load_preview(
            path,
            &PreviewOptions {
                locale,
                icon_size: pixel_size,
            },
        )
        .map_err(load_status)?;
        // 预览只展示版本号，沿用主程序的 SDK 映射，省略系统代号。
        let android_version = |sdk: Option<i64>| {
            let name = sdk.and_then(apkinfo_core::info::android_version_name)?;
            let version = name.split(" (").next()?;
            Some(version.strip_suffix(".0").unwrap_or(version))
        };
        let metadata = json!({
            "name": info.label,
            "packageName": info.package_name,
            "versionCode": info.version_code,
            "versionName": info.version_name,
            "minSdk": info.min_sdk_version,
            "targetSdk": info.target_sdk_version,
            "compileSdk": info.compile_sdk_version,
            "minAndroid": android_version(info.min_sdk_version),
            "targetAndroid": android_version(info.target_sdk_version),
            "compileAndroid": android_version(info.compile_sdk_version),
            "fileSize": info.size,
            "architectures": info.native_codes,
            "permissionCount": info.permission_count,
        });
        let mut result = ApkResult::with_icon(info.icon);
        result.metadata = serde_json::to_vec(&metadata)
            .map_err(|_| INTERNAL_ERROR)?
            .into();
        Ok(result)
    };
    unsafe { with_path(path, parse) }
}

/// 只读取主图标。用 apk_result_free 释放结果。
///
/// # Safety
/// path 必须指向调用期间可读的 NUL 结尾字符串。
#[no_mangle]
pub unsafe extern "C" fn apk_thumbnail(path: *const c_char, pixel_size: u32) -> ApkResult {
    let parse = |path: &Path| {
        load_thumbnail(path, pixel_size)
            .map(ApkResult::with_icon)
            .map_err(load_status)
    };
    unsafe { with_path(path, parse) }
}

/// 释放所有 Rust 缓冲并清空原结构。同一地址可重复释放。
///
/// # Safety
/// result 必须为空指针，或指向本库返回且未被改写的唯一可写结果。
#[no_mangle]
pub unsafe extern "C" fn apk_result_free(result: *mut ApkResult) {
    // SAFETY: 按接口契约，非空指针唯一指向调用方持有的原始结构。
    if let Some(result) = unsafe { result.as_mut() } {
        *result = ApkResult::default();
    }
}

#[cfg(test)]
mod tests;
