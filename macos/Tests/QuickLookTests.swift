import AppKit
import QuickLookThumbnailing

/// 不注册扩展。先检查系统按 Info.plist 加载的 Objective-C 入口，再验证缩略图绘制。
enum QuickLookTests {
  @MainActor
  static func run() {
    precondition(NSStringFromClass(APKPreviewViewController.self) == "APKPreviewViewController")
    precondition(NSStringFromClass(APKThumbnailProvider.self) == "APKThumbnailProvider")
    precondition(
      APKPreviewViewController.instancesRespond(
        to: NSSelectorFromString("preparePreviewOfFileAtURL:completionHandler:")))
    precondition(
      APKThumbnailProvider.instancesRespond(
        to: NSSelectorFromString("provideThumbnailForFileRequest:completionHandler:")))

    // 用不透明的横向图标检查居中、等比缩放和 Retina 下的覆盖范围。
    let source = canvas(width: 16, height: 8)
    source.setFillColor(gray: 1, alpha: 1)
    source.fill(CGRect(x: 0, y: 0, width: 16, height: 8))
    let image = source.makeImage()!
    let reply = APKThumbnailProvider.makeReply(image, size: CGSize(width: 64, height: 64))
    if reply.responds(to: NSSelectorFromString("setIconFlavor:")),
      reply.responds(to: NSSelectorFromString("iconFlavor"))
    {
      precondition((reply.value(forKey: "iconFlavor") as? NSNumber)?.intValue == 0)
    }
    for (side, transform) in [(32, 1), (64, 1), (64, 2)] {
      let context = canvas(width: side, height: side)
      context.scaleBy(x: CGFloat(transform), y: CGFloat(transform))
      APKThumbnailProvider.draw(image, in: context)
      let bytes = context.data!.assumingMemoryBound(to: UInt8.self)
      for y in 0..<side {
        let expected: UInt8 = (side / 4..<side * 3 / 4).contains(y) ? 255 : 0
        for x in 0..<side {
          precondition(bytes[y * context.bytesPerRow + 4 * x + 3] == expected)
        }
      }
    }
    print("Quick Look entry points and drawing OK")
  }

  private static func canvas(width: Int, height: Int) -> CGContext {
    CGContext(
      data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: 0,
      space: CGColorSpaceCreateDeviceRGB(),
      bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue | CGBitmapInfo.byteOrder32Big.rawValue
    )!
  }
}
