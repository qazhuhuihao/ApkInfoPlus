import QuickLookThumbnailing

@objc(APKThumbnailProvider)
final class APKThumbnailProvider: QLThumbnailProvider {
  override func provideThumbnail(
    for request: QLFileThumbnailRequest,
    _ handler: @escaping (QLThumbnailReply?, Error?) -> Void
  ) {
    do {
      let size = request.maximumSize
      let pixels = min(1024, ceil(max(size.width, size.height) * request.scale))
      let image = try autoreleasepool {
        try APKParser.thumbnail(url: request.fileURL, pixelSize: Int(pixels))
      }
      // 没有可用图标时交给系统回退，不再请求完整预览。
      guard let image else { throw CocoaError(.fileReadUnknown) }
      let reply = QLThumbnailReply(contextSize: size) { context in
        Self.draw(image, in: context)
        return true
      }
      handler(reply, nil)
    } catch {
      handler(nil, error)
    }
  }

  static func draw(_ image: CGImage, in context: CGContext) {
    // Retina 位图可能仍使用像素坐标。以实际画布换算，避免重复或遗漏 scale。
    let pixels = CGRect(x: 0, y: 0, width: context.width, height: context.height)
    let bounds = context.convertToUserSpace(pixels)
    let scale = min(bounds.width / CGFloat(image.width), bounds.height / CGFloat(image.height))
    let width = CGFloat(image.width) * scale
    let height = CGFloat(image.height) * scale
    let rect = CGRect(
      x: bounds.midX - width / 2, y: bounds.midY - height / 2,
      width: width, height: height)
    context.interpolationQuality = .high
    context.draw(image, in: rect)
  }
}
