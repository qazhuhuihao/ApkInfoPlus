use super::*;
use crate::load::load;
use std::path::PathBuf;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("testdata/resbrowse")
        .join(name)
}

#[test]
fn missing_icon_is_not_a_failed_preview() {
    for name in ["plain.apk", "obfuscated.apk"] {
        let path = fixture(name);
        let preview = load_preview(&path, &PreviewOptions::default()).unwrap();
        let full = load(&path).unwrap().info;
        assert_eq!(preview.package_name, full.meta.package_name);
        assert_eq!(preview.size, full.size);
        assert_eq!(preview.compile_sdk_version, full.meta.compile_sdk_version);
        assert_eq!(preview.permission_count, full.meta.permissions.len());
        assert!(preview.icon.is_none());
        assert!(load_thumbnail(&path, 128).unwrap().is_none());
    }
}

#[test]
fn rejects_invalid_sizes_and_unsupported_packages() {
    for size in [0, 1025, u32::MAX] {
        assert!(load_thumbnail(&fixture("plain.apk"), size).is_err());
    }
    for path in ["sample.xapk", "sample.apks", "sample.apkm", "sample.aab"] {
        assert!(matches!(
            load_thumbnail(Path::new(path), 256),
            Err(LoadError::Other(_))
        ));
    }
    assert!(matches!(
        load_thumbnail(&fixture("make.sh"), 256),
        Err(LoadError::Zip(_))
    ));
}

#[test]
fn bitmap_preserves_original_bytes() {
    let reader = ApkReader::open(fixture("plain.apk")).unwrap();
    let path = "res/mipmap-xxhdpi-v4/ic.png";
    let original = reader.read_file(path).unwrap();
    let Some(IconData::Encoded(bytes)) = extract_icon(reader, None, path.to_owned(), 128) else {
        panic!("expected encoded PNG");
    };
    assert_eq!(bytes, original);
    assert!(encoded(b"not an image".to_vec()).is_none());
}

#[test]
fn unrenderable_adaptive_icon_falls_back_to_raster() {
    // 此包 anydpi XML 引用的默认矢量缺少 pathData，xxhdpi 有位图备选。
    let reader = ApkReader::open(fixture("plain.apk")).unwrap();
    let expected = reader.read_file("res/mipmap-xxhdpi-v4/ic.png").unwrap();
    let table = reader.read_table(MAX_RESOURCE_TABLE);
    let Some(IconData::Encoded(bytes)) = extract_icon(reader, table, "@res/0x7f040000".into(), 64)
    else {
        panic!("expected fallback PNG");
    };
    assert_eq!(bytes, expected);
}

#[test]
fn vector_matches_full_renderer_at_requested_sizes() {
    let path = "res/drawable-v21/vec.xml";
    let mut full = load(&fixture("plain.apk")).unwrap();
    let candidate = icon::IconCandidate::from_path(path, None);
    for size in [64, 128] {
        let reader = ApkReader::open(fixture("plain.apk")).unwrap();
        let table = reader.read_table(MAX_RESOURCE_TABLE);
        let Some(IconData::Rgba(img)) = extract_icon(reader, table, path.into(), size) else {
            panic!("expected rendered vector");
        };
        assert_eq!((img.width, img.height), (size, size));
        let expected = full.session.render(&candidate, size, false).unwrap();
        assert_eq!(img.data, expected.data);
    }
}

#[test]
fn reads_resource_table_only_for_references_and_drawables() {
    let reader = ApkReader::open(fixture("plain.apk")).unwrap();
    let bitmap = Some("res/drawable/logo.png");
    assert!(table_for(&reader, Some("Title"), bitmap).is_none());
    assert!(table_for(&reader, None, None).is_none());
    let label = "@res/0x7f060000";
    let table = table_for(&reader, Some(label), bitmap).unwrap();
    assert_eq!(
        resolve_label(label.into(), Some(&table), Some("zh-CN")),
        "Test"
    );
    assert_eq!(resolve_label(label.into(), None, None), label);
}

#[test]
fn activity_alias_icon_is_a_fallback() {
    use crate::manifest::tests::el as element;
    let filter = element(
        "intent-filter",
        &[],
        vec![
            element("action", &[("name", "android.intent.action.MAIN")], vec![]),
            element(
                "category",
                &[("name", "android.intent.category.LAUNCHER")],
                vec![],
            ),
        ],
    );
    let alias = element("activity-alias", &[("icon", "other.png")], vec![filter]);
    let mut root = element(
        "manifest",
        &[],
        vec![element("application", &[], vec![alias])],
    );
    assert_eq!(icon_reference(&root).as_deref(), Some("other.png"));
    root.children[0]
        .attributes
        .insert("icon".into(), "app.png".into());
    assert_eq!(icon_reference(&root).as_deref(), Some("app.png"));
}
