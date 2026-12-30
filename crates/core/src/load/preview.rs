//! 单 APK 的一次性读取。返回值不持有 ZIP 句柄、资源表或渲染会话。

use super::{icon_resources, main_icon_path, LoadError};
use crate::apk::{resolve_icon_paths, ApkReader};
use crate::arsc::ResourceTable;
use crate::axml::XmlElement;
use crate::icon::{self, IconKind, IconRenderer, IconSource, RgbaImage};
use crate::info::ArchiveKind;
use crate::manifest;
use crate::model::ApkMeta;
use crate::strres::parse_res_ref;
use std::path::Path;

// 自动预览可能批量触发。限制单条目的解压量，不改变完整加载的上限。
const MAX_RESOURCE_TABLE: u64 = 64 * 1024 * 1024;
const MAX_ENTRY: u64 = 16 * 1024 * 1024;
const MAX_ICON_SIZE: u32 = 1024;

#[derive(Debug, Clone, Copy)]
pub struct PreviewOptions<'a> {
    /// Android 资源语言（例如 zh-CN），未命中时使用默认应用名。
    pub locale: Option<&'a str>,
    /// XML 图标的目标边长，单位为像素，范围 1..=1024。
    pub icon_size: u32,
}

impl Default for PreviewOptions<'_> {
    fn default() -> Self {
        Self {
            locale: None,
            icon_size: 256,
        }
    }
}

#[derive(Debug)]
pub enum IconData {
    /// PNG、JPEG 或 WebP 原始字节。只检查图片头，调用方负责按显示尺寸解码。
    Encoded(Vec<u8>),
    /// Android drawable 按请求尺寸渲染的非预乘 RGBA8。
    Rgba(RgbaImage),
}

#[derive(Debug)]
pub struct PreviewInfo {
    /// 文件大小（字节）。
    pub size: u64,
    pub package_name: Option<String>,
    /// 优先返回指定语言下的名称；无法解析资源 ID 时保留原引用。
    pub label: Option<String>,
    pub version_name: Option<String>,
    pub version_code: Option<i64>,
    pub min_sdk_version: Option<i64>,
    pub target_sdk_version: Option<i64>,
    pub compile_sdk_version: Option<i64>,
    /// 从 ZIP 路径提取的 ABI，去重后按名称排序。
    pub native_codes: Vec<String>,
    pub permission_count: usize,
    pub icon: Option<IconData>,
}

/// 读取单个 APK 的基础信息和主图标，不扫描 DEX、签名或原生库内容。
/// 资源表或图标缺失时保留可解析字段。分包和 AAB 请使用 [`super::load`]。
/// 清单和每个图标条目解压上限 16 MiB，资源表 64 MiB。清单不可读时返回错误，
/// 资源表或图标超限时按缺失处理。
pub fn load_preview(path: &Path, options: &PreviewOptions<'_>) -> Result<PreviewInfo, LoadError> {
    let (reader, root) = open_apk(path, options.icon_size)?;
    let mut meta = ApkMeta::default();
    manifest::read_identity(&root, &mut meta);
    let permission_count = manifest::permissions(&root).count();
    let label = root
        .child("application")
        .and_then(|app| app.attr("label"))
        .map(str::to_owned);
    let icon = icon_reference(&root);
    drop(root);

    let table = table_for(&reader, label.as_deref(), icon.as_deref());
    let label = label.map(|value| resolve_label(value, table.as_ref(), options.locale));
    Ok(PreviewInfo {
        size: std::fs::metadata(path)?.len(),
        package_name: meta.package_name,
        label,
        version_name: meta.version_name,
        version_code: meta.version_code,
        min_sdk_version: meta.min_sdk_version,
        target_sdk_version: meta.target_sdk_version,
        compile_sdk_version: meta.compile_sdk_version,
        native_codes: reader.native_codes(),
        permission_count,
        icon: icon.and_then(|reference| extract_icon(reader, table, reference, options.icon_size)),
    })
}

/// 只提取单个 APK 的主图标。无可用图标返回 Ok(None)。
/// size 为 XML 图标边长（1..=1024 像素），位图直接返回编码数据。
/// 与 [`load_preview`] 使用相同的解压限制和候选顺序，最多尝试前 4 个候选。
pub fn load_thumbnail(path: &Path, size: u32) -> Result<Option<IconData>, LoadError> {
    let (reader, root) = open_apk(path, size)?;
    let Some(reference) = icon_reference(&root) else {
        return Ok(None);
    };
    drop(root);
    let table = table_for(&reader, None, Some(&reference));
    Ok(extract_icon(reader, table, reference, size))
}

fn open_apk(path: &Path, size: u32) -> Result<(ApkReader, XmlElement), LoadError> {
    if !(1..=MAX_ICON_SIZE).contains(&size) {
        return Err(LoadError::Other(format!(
            "icon size must be 1..={MAX_ICON_SIZE}"
        )));
    }
    if ArchiveKind::from_path(path) != ArchiveKind::Apk {
        return Err(LoadError::Other("preview requires a single APK".into()));
    }
    let reader = ApkReader::open(path).map_err(|e| LoadError::Zip(e.to_string()))?;
    let root = reader
        .read_manifest(MAX_ENTRY)
        .and_then(|doc| doc.children.into_iter().find(|el| el.name == "manifest"))
        .ok_or(LoadError::NoManifest)?;
    Ok((reader, root))
}

fn icon_reference(root: &XmlElement) -> Option<String> {
    let app = root.child("application")?;
    app.attr("icon")
        .or_else(|| manifest::launchers(app).find_map(|activity| activity.attr("icon")))
        .map(str::to_owned)
}

/// 名称是字面量且图标直接指向位图时，无需解压整张资源表。
fn table_for(reader: &ApkReader, label: Option<&str>, icon: Option<&str>) -> Option<ResourceTable> {
    let needs_label = label.and_then(parse_res_ref).is_some();
    let needs_icon = icon.is_some_and(|path| !icon::is_bitmap_path(path));
    if needs_label || needs_icon {
        reader.read_table(MAX_RESOURCE_TABLE)
    } else {
        None
    }
}

fn resolve_label(value: String, table: Option<&ResourceTable>, locale: Option<&str>) -> String {
    let (Some(id), Some(table)) = (parse_res_ref(&value), table) else {
        return value;
    };
    locale
        .and_then(|language| table.string_value(id, Some(language)))
        .or_else(|| table.string_value(id, None))
        .unwrap_or(value)
}

struct PreviewSource(ApkReader);

impl IconSource for PreviewSource {
    fn read(&mut self, path: &str) -> Option<Vec<u8>> {
        self.0.read_limited(path, MAX_ENTRY)
    }

    fn file_names(&mut self) -> Vec<String> {
        self.0.list_files()
    }
}

fn encoded(bytes: Vec<u8>) -> Option<IconData> {
    let (w, h) = icon::bitmap_dimensions(&bytes)?;
    (w > 0 && h > 0).then_some(IconData::Encoded(bytes))
}

fn extract_icon(
    reader: ApkReader,
    table: Option<ResourceTable>,
    reference: String,
    size: u32,
) -> Option<IconData> {
    let mut source = PreviewSource(reader);
    let mut meta = ApkMeta {
        application_icon: Some(reference),
        ..Default::default()
    };
    if let Some(table) = &table {
        resolve_icon_paths(table, &mut meta);
    }
    let path = main_icon_path(&meta)?;
    // 直接命中主位图时不生成全量资源摘要，也不解码原始像素。
    let direct_bitmap =
        icon::is_bitmap_path(path) && !path.to_ascii_lowercase().contains("_round.");
    if direct_bitmap {
        if let Some(icon) = source.read(path).and_then(encoded) {
            return Some(icon);
        }
    }

    let resources = table
        .map(|t| icon_resources(t.resources_with(icon::keep_render_string)))
        .unwrap_or_default();
    let candidates =
        icon::collect_candidates(&mut source, &resources, Some(path), &meta.icon_paths);
    // 构造渲染器后只需它内部的索引，多个候选共享解析缓存。
    let mut renderer = IconRenderer::new(&mut source, &resources);
    drop(resources);
    for candidate in candidates.into_iter().take(4) {
        if direct_bitmap && candidate.path == path {
            continue;
        }
        if candidate.kind == IconKind::Bitmap {
            if let Some(icon) = renderer.raw_bytes(&candidate).and_then(encoded) {
                return Some(icon);
            }
        }
        if let Ok(image) = renderer.render_path(&candidate.path, size, false) {
            return Some(IconData::Rgba(image));
        }
    }
    None
}

#[cfg(test)]
mod tests;
