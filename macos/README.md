# 在 macOS 用 Swift 读取单个 APK

本模块为两个原生扩展准备共享的解析与图像处理代码。命令行测试直接链接静态库，无需注册 Finder 扩展。

## 构建和验证

在仓库根目录运行，使用已有的 ARM64 Rust 工具链和 Apple Command Line Tools。

```sh
bash scripts/build-macos-ffi.sh
bash scripts/build-macos-ffi.sh --test
bash scripts/build-macos-ffi.sh --test "/path/to/app.apk"
cargo test --locked -p apkinfo-ffi
```

脚本从主应用的 Info.plist 读取部署目标，同时传给 Rust、C 和 Swift 编译器。默认输出为 `target/aarch64-apple-darwin/release/libapkinfo_ffi.a`，支持通过 `CARGO_TARGET_DIR` 指定构建目录。

`--test` 先验证仓库的无图标 APK、异常输入和释放行为。可追加多个带图标的本地 APK，测试依次请求 64、128、256 像素，在 Rust 结果释放后绘制图像并比较两个入口的像素。测试只读取样本。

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
