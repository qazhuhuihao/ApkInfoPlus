import APKInfoFFI
import CoreGraphics
import Foundation
import ImageIO

enum APKParserError: Error {
  case invalidArgument
  case loadFailed
  case internalError
  case invalidResult
}

/// 同步调用，调用方在后台执行。每次请求独立，返回值不引用 Rust 内存。
enum APKParser {
  static func preview(url: URL, locale: String? = nil, iconSize: Int = 256) throws -> APKPreview {
    let size = try requestSize(url: url, pixels: iconSize)
    guard locale?.utf8.contains(0) != true else { throw APKParserError.invalidArgument }
    var result = url.withUnsafeFileSystemRepresentation { path in
      if let locale {
        return locale.withCString { apk_preview(path, $0, size) }
      }
      return apk_preview(path, nil, size)
    }
    defer { apk_result_free(&result) }
    try check(result.status)
    let metadata = try JSONDecoder().decode(APKMetadata.self, from: copy(result.metadata))
    return APKPreview(metadata: metadata, icon: try image(result, maxPixels: iconSize))
  }

  static func thumbnail(url: URL, pixelSize: Int) throws -> CGImage? {
    let size = try requestSize(url: url, pixels: pixelSize)
    var result = url.withUnsafeFileSystemRepresentation { apk_thumbnail($0, size) }
    defer { apk_result_free(&result) }
    try check(result.status)
    return try image(result, maxPixels: pixelSize)
  }

  private static func requestSize(url: URL, pixels: Int) throws -> UInt32 {
    guard url.isFileURL, !url.path.utf8.contains(0), let size = UInt32(exactly: pixels) else {
      throw APKParserError.invalidArgument
    }
    return size
  }

  private static func check(_ status: Int32) throws {
    switch Int(status) {
    case APK_OK: return
    case APK_INVALID_ARGUMENT: throw APKParserError.invalidArgument
    case APK_LOAD_FAILED: throw APKParserError.loadFailed
    default: throw APKParserError.internalError
    }
  }

  private static func copy(_ buffer: ApkBuffer) throws -> Data {
    guard let data = buffer.data, buffer.length > 0 else { throw APKParserError.invalidResult }
    return Data(bytes: data, count: buffer.length)
  }

  private static func image(_ result: ApkResult, maxPixels: Int) throws -> CGImage? {
    switch Int(result.format) {
    case APK_ICON_NONE:
      return nil
    case APK_ICON_ENCODED:
      return downsample(try copy(result.icon), maxPixels: maxPixels)
    case APK_ICON_RGBA8:
      let width = Int(result.width)
      let height = Int(result.height)
      guard width == maxPixels, height == maxPixels, width > 0, width <= 1024,
        result.icon.length == width * height * 4,
        let provider = CGDataProvider(data: try copy(result.icon) as CFData),
        let colorSpace = CGColorSpace(name: CGColorSpace.sRGB)
      else { throw APKParserError.invalidResult }
      // 核心输出的是按行排列的非预乘 RGBA8。CGImage 持有 provider，延迟绘制也有效。
      return CGImage(
        width: width, height: height, bitsPerComponent: 8, bitsPerPixel: 32,
        bytesPerRow: width * 4, space: colorSpace,
        bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.last.rawValue),
        provider: provider, decode: nil, shouldInterpolate: true, intent: .defaultIntent
      )
    default:
      throw APKParserError.invalidResult
    }
  }

  /// 直接解码目标尺寸，避免先展开全分辨率位图。损坏的图标不影响基础信息。
  private static func downsample(_ bytes: Data, maxPixels: Int) -> CGImage? {
    let sourceOptions = [kCGImageSourceShouldCache: false] as CFDictionary
    guard let source = CGImageSourceCreateWithData(bytes as CFData, sourceOptions) else {
      return nil
    }
    let options: [CFString: Any] = [
      kCGImageSourceCreateThumbnailFromImageAlways: true,
      kCGImageSourceCreateThumbnailWithTransform: true,
      kCGImageSourceShouldCacheImmediately: true,
      kCGImageSourceThumbnailMaxPixelSize: maxPixels,
    ]
    return CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary)
  }
}
