import Quartz
import SwiftUI

@objc(APKPreviewViewController)
final class APKPreviewViewController: NSViewController, QLPreviewingController {
  override func loadView() {
    view = NSView(frame: NSRect(x: 0, y: 0, width: 520, height: 320))
    preferredContentSize = view.frame.size
  }

  func preparePreviewOfFile(at url: URL) async throws {
    let preview = try await Task.detached(priority: .userInitiated) {
      try autoreleasepool {
        try APKParser.preview(url: url, locale: Locale.preferredLanguages.first)
      }
    }.value
    try Task.checkCancellation()
    let content = PreviewContent(preview: preview, fileName: url.lastPathComponent)
    let host = NSHostingView(rootView: content)
    host.frame = view.bounds
    host.autoresizingMask = [.width, .height]
    view.addSubview(host)
  }
}

private struct PreviewContent: View {
  let preview: APKPreview
  let fileName: String

  var body: some View {
    let info = preview.metadata
    VStack(alignment: .leading, spacing: 12) {
      HStack(spacing: 16) {
        Group {
          if let icon = preview.icon {
            Image(decorative: icon, scale: 1).resizable()
          } else {
            Image(systemName: "shippingbox").resizable().foregroundColor(.secondary)
          }
        }
        .scaledToFit()
        .frame(width: 72, height: 72)
        VStack(alignment: .leading, spacing: 5) {
          Text(verbatim: info.name ?? fileName).font(.title2).bold()
          if let package = info.packageName {
            Text(verbatim: package).foregroundColor(.secondary).truncationMode(.middle)
          }
          if let version = versionText(info) {
            Text(verbatim: version).font(.callout)
          }
        }
      }
      Divider()
      row(
        "文件大小",
        ByteCountFormatter.string(
          fromByteCount: Int64(clamping: info.fileSize),
          countStyle: .file))
      let sdk = [
        info.minSdk.map { "min \($0)" }, info.targetSdk.map { "target \($0)" },
        info.compileSdk.map { "compile \($0)" },
      ].compactMap { $0 }
      if !sdk.isEmpty { row("Android SDK", sdk.joined(separator: "  ·  ")) }
      if !info.architectures.isEmpty { row("架构", info.architectures.joined(separator: ", ")) }
      row("声明权限", String(info.permissionCount))
    }
    .lineLimit(1)
    .padding(24)
    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .center)
  }

  private func row(_ label: String, _ value: String) -> some View {
    HStack(spacing: 16) {
      Text(verbatim: label).foregroundColor(.secondary).frame(width: 90, alignment: .leading)
      Text(verbatim: value)
    }
  }

  private func versionText(_ info: APKMetadata) -> String? {
    guard let code = info.versionCode else { return info.versionName }
    guard let name = info.versionName else { return "versionCode \(code)" }
    return "\(name) (\(code))"
  }
}
