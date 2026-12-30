use super::*;
use apkinfo_core::icon::RgbaImage;
use std::ffi::CString;

fn fixture() -> CString {
    CString::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../core/testdata/resbrowse/plain.apk"
    ))
    .unwrap()
}

#[test]
fn invalid_inputs_return_empty_buffers() {
    let invalid = [0xff_u8, 0];
    let file = fixture();
    let cases = unsafe {
        [
            apk_preview(ptr::null(), ptr::null(), 256),
            apk_thumbnail(c"".as_ptr(), 1),
            apk_thumbnail(invalid.as_ptr().cast(), 64),
            apk_preview(file.as_ptr(), invalid.as_ptr().cast(), 128),
            apk_thumbnail(file.as_ptr(), 0),
            apk_preview(file.as_ptr(), ptr::null(), 1025),
            apk_preview(c"split.xapk".as_ptr(), ptr::null(), 256),
        ]
    };
    for result in cases {
        assert_eq!(result.status, INVALID_ARGUMENT);
        assert!(result.metadata.data.is_null() && result.icon.data.is_null());
    }
    let missing = unsafe { apk_thumbnail(c"missing.apk".as_ptr(), 128) };
    assert_eq!(missing.status, LOAD_FAILED);
}

#[test]
fn metadata_survives_missing_icon() {
    let file = fixture();
    let mut result = unsafe { apk_preview(file.as_ptr(), c"zh-CN".as_ptr(), 128) };
    assert_eq!(result.status, 0);
    assert!(!result.metadata.data.is_null() && result.metadata.length > 0);
    let json = unsafe { std::slice::from_raw_parts(result.metadata.data, result.metadata.length) };
    let meta: serde_json::Value = serde_json::from_slice(json).unwrap();
    assert_eq!(meta["packageName"], "com.example.res");
    assert_eq!(meta["compileSdk"], 36);
    assert_eq!(result.format, 0);
    assert!(result.icon.data.is_null());
    unsafe { apk_result_free(&mut result) };
    assert!(result.metadata.data.is_null());
    assert_eq!(result.metadata.length, 0);
    let thumbnail = unsafe { apk_thumbnail(file.as_ptr(), 128) };
    assert_eq!(thumbnail.status, 0);
    assert_eq!(thumbnail.format, 0);
    assert!(thumbnail.metadata.data.is_null());
}

#[test]
fn both_buffers_are_released_and_cleared() {
    let image = RgbaImage {
        width: 2,
        height: 1,
        data: vec![31; 8],
    };
    let mut result = ApkResult::with_icon(Some(IconData::Rgba(image)));
    result.metadata = b"{}".to_vec().into();
    assert_eq!(
        (
            result.format,
            result.width,
            result.height,
            result.icon.length
        ),
        (RGBA8, 2, 1, 8)
    );
    unsafe {
        apk_result_free(&mut result);
        apk_result_free(&mut result);
        apk_result_free(ptr::null_mut());
    }
    assert!(result.metadata.data.is_null() && result.icon.data.is_null());
    assert_eq!(
        (
            result.format,
            result.width,
            result.height,
            result.icon.length
        ),
        (0, 0, 0, 0)
    );
    let mut result = ApkResult::with_icon(Some(IconData::Encoded(vec![1, 2, 3])));
    assert_eq!((result.format, result.icon.length), (ENCODED, 3));
    unsafe { apk_result_free(&mut result) };
}

#[test]
fn panic_becomes_a_status_code() {
    let result = guarded(|| panic!("test panic"));
    assert_eq!(result.status, INTERNAL_ERROR);
    assert!(result.metadata.data.is_null() && result.icon.data.is_null());
}
