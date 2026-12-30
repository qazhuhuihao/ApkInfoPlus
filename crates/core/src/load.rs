//! 完整加载 [`load()`] 返回可继续渲染和导出的 [`Loaded`]。
//! 只读一个 APK 时，按需选择 [`load_preview`] 或 [`load_thumbnail`]。
//! 预览结果已经含图标，同一请求无需再调用缩略图接口。
//!
//! ```no_run
//! use apkinfo_core::load::{load_preview, IconData, PreviewOptions};
//! use std::path::Path;
//!
//! let options = PreviewOptions { locale: Some("zh-CN"), icon_size: 128 };
//! let preview = load_preview(Path::new("example.apk"), &options)?;
//! match preview.icon {
//!     Some(IconData::Encoded(bytes)) => println!("原始位图 {} 字节", bytes.len()),
//!     Some(IconData::Rgba(img)) => println!("渲染图标 {} × {}", img.width, img.height),
//!     None => println!("无可用图标"),
//! }
//! # Ok::<(), apkinfo_core::load::LoadError>(())
//! ```

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use crate::apk::ApkReader;
use crate::archive;
use crate::icon::{
    self, collect_candidates, IconCandidate, IconKind, IconRenderer, IconSource, RgbaImage,
};
use crate::info::{ApkInfo, ArchiveKind};
use crate::model::{ApkMeta, ResourceInfo};

mod preview;
pub use preview::{load_preview, load_thumbnail, IconData, PreviewInfo, PreviewOptions};

#[derive(Debug, thiserror::Error)]
pub enum LoadError {
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Zip(String),
    #[error("AndroidManifest.xml not found or unreadable")]
    NoManifest,
    #[error("AAB base/manifest/AndroidManifest.xml not found or unreadable")]
    NoBundleManifest,
    #[error("archive contains no base apk")]
    NoBaseApk,
    #[error("{0}")]
    Other(String),
}

/// 归档包外层附带的图标条目名（伪路径，`IconSession::read` 识别）。
pub const ARCHIVE_ICON_PATH: &str = "__archive__/icon.png";

/// 解析后仍然需要的一切：打开着的 APK（zip）+ 资源表索引，供切换图标 / 导出时复用。
pub struct IconSession {
    reader: ApkReader,
    /// Arc：渲染时要同时借 `&mut self`（作为 IconSource）与资源表，克隆句柄绕开借用冲突。
    resources: Arc<BTreeMap<u32, ResourceInfo>>,
    /// 归档包的外层图标（manifest.icon / icon.png）。
    archive_icon: Option<Vec<u8>>,
}

impl IconSource for IconSession {
    fn read(&mut self, path: &str) -> Option<Vec<u8>> {
        if path == ARCHIVE_ICON_PATH {
            return self.archive_icon.clone();
        }
        self.reader.read_file(path)
    }
    fn file_names(&mut self) -> Vec<String> {
        self.reader.list_files()
    }
}

impl IconSession {
    pub fn render(
        &mut self,
        c: &IconCandidate,
        size: u32,
        transparent_bg: bool,
    ) -> Result<RgbaImage, String> {
        if c.path == ARCHIVE_ICON_PATH {
            return self
                .archive_icon
                .as_deref()
                .and_then(icon::decode_bitmap)
                .ok_or_else(|| "archive icon cannot be decoded".to_string());
        }
        let (resources, me) = self.renderer();
        let mut renderer = IconRenderer::new(me, &resources);
        renderer
            .render_candidate(c, size, transparent_bg)
            .map_err(|e| e.to_string())
    }

    pub fn export_svg(&mut self, c: &IconCandidate) -> Result<String, String> {
        let (resources, me) = self.renderer();
        let mut renderer = IconRenderer::new(me, &resources);
        renderer.export_svg(c).map_err(|e| e.to_string())
    }

    pub fn raw_bytes(&mut self, c: &IconCandidate) -> Option<Vec<u8>> {
        self.read(&c.path)
    }

    /// 「导出原始文件」的内容，规则见 [`IconRenderer::export_original`]。
    pub fn export_original(&mut self, c: &IconCandidate) -> Option<Vec<u8>> {
        if c.path == ARCHIVE_ICON_PATH {
            return self.archive_icon.clone();
        }
        let (resources, me) = self.renderer();
        IconRenderer::new(me, &resources).export_original(c)
    }

    /// 导出 PNG 的文件内容，规则见 [`icon::export_png_bytes`]。
    pub fn export_png(&mut self, c: &IconCandidate, default_size: u32) -> Result<Vec<u8>, String> {
        let raw = self.raw_bytes(c);
        icon::export_png_bytes(c, raw, default_size, |size| self.render(c, size, true).ok())
            .ok_or_else(|| format!("icon cannot be rendered: {}", c.path))
    }

    pub fn resources(&self) -> &BTreeMap<u32, ResourceInfo> {
        &self.resources
    }

    fn renderer(&mut self) -> (Arc<BTreeMap<u32, ResourceInfo>>, &mut Self) {
        (self.resources.clone(), self)
    }
}

pub struct Loaded {
    pub info: ApkInfo,
    pub candidates: Vec<IconCandidate>,
    pub session: IconSession,
}

pub fn load(path: &Path) -> Result<Loaded, LoadError> {
    let size = std::fs::metadata(path)?.len();
    let kind = ArchiveKind::from_path(path);
    if kind.is_archive() {
        load_archive(path, size, kind)
    } else {
        load_single(path, size, kind)
    }
}

fn load_single(path: &Path, size: u64, kind: ArchiveKind) -> Result<Loaded, LoadError> {
    let reader = ApkReader::open(path).map_err(|e| LoadError::Zip(e.to_string()))?;
    finish(path, size, kind, reader, None)
}

fn load_archive(path: &Path, size: u64, kind: ArchiveKind) -> Result<Loaded, LoadError> {
    let mut contents = archive::read_archive(path).map_err(LoadError::Zip)?;
    let kind = archive::effective_kind(kind, &contents).map_err(LoadError::Other)?;
    if kind == ArchiveKind::Apk {
        // 改了扩展名的 APK（zip 根目录就是 AndroidManifest.xml）。
        let reader = ApkReader::open(path).map_err(|e| LoadError::Zip(e.to_string()))?;
        return finish(path, size, ArchiveKind::Apk, reader, None);
    }
    // take 而不是 clone：base.apk 可以有上百 MB，解析期不该在内存里放两份。
    let base_bytes = contents.base_bytes.take().ok_or(LoadError::NoBaseApk)?;
    let reader = ApkReader::from_bytes(base_bytes).map_err(|e| LoadError::Zip(e.to_string()))?;
    finish(path, size, kind, reader, Some(contents))
}

fn finish(
    path: &Path,
    size: u64,
    kind: ArchiveKind,
    mut reader: ApkReader,
    contents: Option<archive::ArchiveContents>,
) -> Result<Loaded, LoadError> {
    let mut meta = match reader.parse() {
        Some(m) => m,
        None if contents
            .as_ref()
            .and_then(|c| c.manifest.as_ref())
            .is_some() =>
        {
            Default::default()
        }
        None if kind == ArchiveKind::Aab => return Err(LoadError::NoBundleManifest),
        None => return Err(LoadError::NoManifest),
    };
    if let (Some(c), Some(table)) = (&contents, reader.resource_table()) {
        if let Err(e) = archive::resolve_split_labels(path, &c.apks, table, &mut meta) {
            log::warn!("split labels unavailable: {e}");
        }
    }
    let mut native_libs = reader.native_libs();
    let dex = reader.dex_info();
    // 只留图标解析用得着的条目：drawable / mipmap / color 这几类，以及值里带 res/ 路径或引用的。
    // Chrome 这种带几十种语言的包，全量资源表（每条翻译都是一个 String）要占几十 MB。
    let resources = Arc::new(icon_resources(
        reader.take_resources_with(crate::icon::keep_render_string),
    ));

    let main_icon_path = main_icon_path(&meta).map(str::to_owned);

    let mut info;
    let mut archive_icon = None;
    match contents {
        Some(c) => {
            if let Some(m) = &c.manifest {
                archive::apply_manifest(&mut meta, m);
            }
            let split_names: Vec<String> = c.apks.iter().map(|(n, _)| n.clone()).collect();
            archive::merge_split_hints(&mut meta, archive::infer_from_splits(&split_names));
            info = ApkInfo::new(path.to_path_buf(), size, kind, meta);
            info.archive_app_name = c.manifest.as_ref().and_then(|m| m.name.clone());
            info.split_configs = c
                .manifest
                .as_ref()
                .map(|m| m.split_configs.clone())
                .unwrap_or_default();
            info.splits = archive::build_splits(&c.apks);
            info.obbs = archive::build_obbs(&c.obbs);
            info.total_size = c
                .manifest
                .as_ref()
                .and_then(|m| m.total_size)
                .or(Some(size));
            info.base_apk_entry = c.base_entry.clone();
            info.refresh_text_info();
            native_libs.extend(c.split_native_libs);
            archive_icon = c.icon_bytes;
        }
        None => {
            info = ApkInfo::new(path.to_path_buf(), size, kind, meta);
        }
    }
    info.native_libs = native_libs;
    info.dex = dex;
    info.main_icon_path = main_icon_path;

    let mut session = IconSession {
        reader,
        resources,
        archive_icon,
    };

    let mut candidates = {
        let (resources, me) = session.renderer();
        collect_candidates(
            me,
            &resources,
            info.main_icon_path.as_deref(),
            &info.meta.icon_paths,
        )
    };
    if session.archive_icon.is_some() {
        // 归档包自带的图标优先展示：它是发布者挑好的最终样子。
        let mut c = IconCandidate::from_path(ARCHIVE_ICON_PATH, None);
        c.kind = IconKind::Bitmap;
        c.display_label = format!("PNG icon ({})", kind.display_name());
        candidates.insert(0, c);
    }
    let banners =
        icon::banner_candidates(&session.resources, info.meta.banner.as_deref(), &candidates);
    candidates.extend(banners);
    {
        let (resources, me) = session.renderer();
        let mut renderer = IconRenderer::new(me, &resources);
        for c in &mut candidates {
            renderer.annotate(c);
        }
    }
    Ok(Loaded {
        info,
        candidates,
        session,
    })
}

/// 按 density 降序，缺资源表时退到 application / 启动 Activity 的原始引用。
fn main_icon_path(meta: &ApkMeta) -> Option<&str> {
    meta.icon_paths
        .last_key_value()
        .map(|(_, p)| p.as_str())
        .or(meta.application_icon.as_deref())
        .or_else(|| {
            meta.launchable_activities
                .iter()
                .find_map(|a| a.icon.as_deref())
        })
}

/// 过滤给图标渲染器的资源表，见 `finish` 里的说明。
fn icon_resources(mut all: BTreeMap<u32, ResourceInfo>) -> BTreeMap<u32, ResourceInfo> {
    all.retain(|_, r| {
        matches!(
            r.type_name.as_str(),
            "drawable"
                | "mipmap"
                | "color"
                | "attr"
                | "xml"
                | "raw"
                | "anim"
                | "animator"
                | "interpolator"
        ) || (r.type_name == "string" && !r.file_paths.is_empty())
            || r.file_paths.iter().any(|p| {
                p.starts_with("res/")
                    || p.split_once('/')
                        .is_some_and(|(_, path)| path.starts_with("res/"))
            })
            || !r.references.is_empty()
    });
    all
}
