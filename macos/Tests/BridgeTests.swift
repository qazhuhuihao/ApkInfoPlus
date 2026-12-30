// 运行 bash scripts/build-macos-ffi.sh --test [带图标的 APK 文件 ...]
import APKInfoFFI
import CoreGraphics
import Foundation

@main
enum BridgeTests {
  static func main() throws {
    QuickLookTests.run()
    let fixture = URL(fileURLWithPath: "crates/core/testdata/resbrowse/plain.apk")
    try checkMissingIcon(fixture)
    try checkErrors(fixture)
    print("Bridge fixtures OK")
    for (index, path) in CommandLine.arguments.dropFirst().enumerated() {
      let url = URL(fileURLWithPath: path)
      try autoreleasepool {
        for size in [64, 128, 256] {
          let preview = try APKParser.preview(url: url, iconSize: size)
          let thumbnail = try APKParser.thumbnail(url: url, pixelSize: size)
          let expected = try url.resourceValues(forKeys: [.fileSizeKey]).fileSize
          precondition(expected == Int(exactly: preview.metadata.fileSize))
          guard let first = preview.icon, let second = thumbnail else {
            preconditionFailure("Expected icons for sample \(index + 1)")
          }
          precondition(max(first.width, first.height) <= size)
          precondition(first.width == second.width && first.height == second.height)
          // 两个 Rust 结果都已释放，再实际绘制，检查数据生命周期及两个入口输出。
          precondition(pixels(first) == pixels(second))
          print("sample \(index + 1) @\(size) -> \(first.width)x\(first.height)")
        }
      }
    }
  }

  private static func checkMissingIcon(_ url: URL) throws {
    let preview = try APKParser.preview(url: url, locale: "zh-CN")
    precondition(preview.metadata.packageName == "com.example.res")
    precondition(preview.metadata.compileSdk == 36)
    precondition(preview.metadata.versionName == nil)
    precondition(preview.icon == nil)
    let thumbnail = try APKParser.thumbnail(url: url, pixelSize: 128)
    precondition(thumbnail == nil)

    var result = url.withUnsafeFileSystemRepresentation { apk_preview($0, nil, 256) }
    precondition(result.status == APK_OK && result.metadata.length > 0)
    apk_result_free(&result)
    apk_result_free(&result)
    precondition(result.metadata.data == nil && result.metadata.length == 0)
    apk_result_free(nil)
  }

  private static func checkErrors(_ url: URL) throws {
    for size in [-1, 0, 1025, Int.max] {
      do {
        _ = try APKParser.thumbnail(url: url, pixelSize: size)
        preconditionFailure("Invalid size accepted")
      } catch APKParserError.invalidArgument {}
    }
    do {
      _ = try APKParser.preview(url: url, locale: "zh\0CN")
      preconditionFailure("Invalid locale accepted")
    } catch APKParserError.invalidArgument {}
    do {
      _ = try APKParser.preview(
        url: url.deletingLastPathComponent().appendingPathComponent("make.sh"))
      preconditionFailure("Malformed APK accepted")
    } catch APKParserError.loadFailed {}
  }

  private static func pixels(_ image: CGImage) -> [UInt8] {
    let w = image.width
    let h = image.height
    var bytes = [UInt8](repeating: 0, count: w * h * 4)
    bytes.withUnsafeMutableBytes { data in
      let context = CGContext(
        data: data.baseAddress, width: w, height: h, bitsPerComponent: 8,
        bytesPerRow: w * 4, space: CGColorSpaceCreateDeviceRGB(),
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
      )!
      context.draw(image, in: CGRect(x: 0, y: 0, width: w, height: h))
    }
    precondition(bytes.contains { $0 != 0 })
    return bytes
  }
}
