# 在 macOS 用 Swift 读取单个 APK

[预览](APKPreview/PreviewViewController.swift)和[缩略图](APKThumbnail/ThumbnailProvider.swift)共用 Swift 接口，各自静态链接 Rust 解析核心。只处理单个 APK，不依赖主程序进程。命令行测试无需注册 Finder 扩展。

## Quick Look

### ARM64 本地打包与验证

在仓库根目录运行 `bash scripts/package-macos-arm64.sh`，或在末尾指定另一个输出目录。需要已有的 LibChecker 规则包和许可证、Python 3.11+、ARM64 Rust 工具链和 Apple Command Line Tools。脚本默认生成 `dist/APK Info Plus.app`，遇到同名包会停止。先签名两个沙箱扩展，再对宿主做本地临时签名并校验整个包。构建脚本不会安装应用或登记扩展。

两个扩展只匹配 `public.archive.apk` 与 `com.android.package-archive`，不声明通用 ZIP 或归档类型。系统授予对所选文件的只读访问权限。扩展不设置默认打开应用。

需要在当前用户下测试时，可以单独登记本次构建的两个扩展。路径需指向要保留的应用包。

```sh
plugins="$PWD/dist/APK Info Plus.app/Contents/PlugIns"
pluginkit -a "$plugins/APKPreview.appex"
pluginkit -a "$plugins/APKThumbnail.appex"
pluginkit -m -A -D -v -i to.feng.apkinfoplus.preview
pluginkit -m -A -D -v -i to.feng.apkinfoplus.thumbnail
```

核对输出的扩展路径后，在 Finder 中选中一个有图标的 APK，按空格检查应用名、包名和版本，再在启用了图标预览的目录中检查缩略图。无可用图标时，预览仍显示基础信息，缩略图交由系统回退。`qlmanage -p "/path/to/app.apk"` 可以单独检查系统预览面板。导出模式无法可靠验证视图型预览。

移动或移除测试包之前，可用 `pluginkit -r "$plugins/APKPreview.appex"` 和 `pluginkit -r "$plugins/APKThumbnail.appex"` 取消对应路径的测试登记。

## 性能实测

两个扩展共用 [Rust 轻量接口](../crates/core/src/load/preview.rs)。预览只解析展示所需的清单字段、资源和图标，并从 ZIP 条目路径识别 ABI。缩略图只请求主图标。位图保持原编码，由 Swift 按显示尺寸降采样。XML 图标由 Rust 按请求尺寸渲染。

下表来自 macOS 15.8.5 上的 ARM64 Release 测试，使用同一组 10 个 APK，共 224.80 MiB。完整流程包含整包哈希等额外工作。前两行可用于对比 ZIP 读取优化的效果，后两行展示 Quick Look 两种请求各自的开销。

| Rust 解析模式 | 逻辑读取合计 | 典型峰值 RSS | 耗时合计 |
|---|---:|---:|---:|
| 上游 v0.7.0 完整流程 | 539.33 MiB | 16.72 MiB | 1135.10 ms |
| 优化后完整流程 | 270.60 MiB | 16.59 MiB | 1122.20 ms |
| 基础信息和图标 `load_preview` | 7.28 MiB | 5.09 MiB | 67.13 ms |
| 仅图标 `load_thumbnail` | 7.28 MiB | 5.07 MiB | 66.56 ms |

每个样本预热后，用独立进程运行 12 次。耗时取各样本中位数之和，典型峰值 RSS 取各样本峰值中位数的中位数。逻辑读取量另用计数器测量 5 轮，包含预读和重复读取。样本已缓存，无法据此推算 SSD 实际读取量。

测试只覆盖 Rust 解析层。轻量模式包含 XML 图标渲染，不含 Swift 位图解码、扩展启动或 Finder 界面绘制。实际耗时和内存会随资源表、图标格式及并发请求数变化。

## 静态库与命令行验证

在仓库根目录运行，使用已有的 ARM64 Rust 工具链和 Apple Command Line Tools。

```sh
bash scripts/build-macos-ffi.sh
bash scripts/build-macos-ffi.sh --test
bash scripts/build-macos-ffi.sh --test "/path/to/app.apk"
cargo test --locked -p apkinfo-ffi
```

脚本从主应用的 Info.plist 读取部署目标，同时传给 Rust、C 和 Swift 编译器。默认输出为 `target/aarch64-apple-darwin/release/libapkinfo_ffi.a`，支持通过 `CARGO_TARGET_DIR` 指定构建目录。

`--test` 先检查扩展入口、1× 和 2× 图标居中缩放，再验证仓库的无图标 APK、异常输入和释放行为。可追加多个带图标的本地 APK，测试依次请求 64、128、256 像素，在 Rust 结果释放后绘制图像并比较两个入口的像素。测试只读取样本。

## Swift 调用

编译时包含 `macos/Shared/*.swift`，为 Clang 模块添加 `-I crates/apkinfo-ffi/include`，链接上述静态库和 `-liconv`。可参照构建脚本中的 `swiftc -application-extension` 命令。

```swift
let preview = try APKParser.preview(url: url, locale: "zh-CN", iconSize: 256)
let metadata = preview.metadata
let icon = preview.icon
```

仅需缩略图时使用 `try APKParser.thumbnail(url: url, pixelSize: 128)`。预览已经包含图标，同一请求只调用一次。两个入口均为同步方法，建议在后台执行。连续处理多个文件时，每个文件使用独立的 `autoreleasepool`。

- 输入为本地单个 APK 的 URL。尺寸为物理像素，范围 1～1024。语言可省略，未命中时使用默认应用名。
- 预览 JSON 使用 UTF-8 和 camelCase，字段对应 [APKMetadata](Shared/APKMetadata.swift)。文件大小以字节计，版本代码和 SDK 采用可空 64 位整数。
- 位图按原始编码传递，Swift 使用 ImageIO 解码到指定最大边长。XML drawable 返回指定尺寸的非预乘 RGBA8。无可用图标时返回 nil，仍可读取预览字段。
- 参数或容器类型不合规时抛出 `invalidArgument`，读取或解析失败时抛出 `loadFailed`，Rust 内部异常映射到 `internalError`。结构不符合约定时可能抛出 `invalidResult` 或 JSON 解码错误。

## C 接口和内存

[apkinfo.h](../crates/apkinfo-ffi/include/apkinfo.h) 定义三个入口。传入的字符串只在调用期间借用。每次返回一个拥有独立缓冲的 `ApkResult`，错误与无图标通过状态码区分。缓冲区只读，长度不包含结束符。需要跨调用保存的数据必须先复制。

对原结构的地址调用 `apk_result_free(&result)`，释放后它会清零。不可对浅拷贝重复释放，也不可用 Swift 或 C 的分配器单独释放字段。[APKParser](Shared/APKParser.swift) 已通过 defer 统一处理成功和异常路径。
