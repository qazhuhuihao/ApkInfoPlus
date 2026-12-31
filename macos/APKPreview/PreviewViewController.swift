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
    GeometryReader { geometry in
      let compact = geometry.size.width < 460
      ScrollView {
        Group {
          if compact {
            compactContent(spacing: geometry.size.height < 300 ? 6 : 10)
          } else {
            wideContent
          }
        }
        .padding(.horizontal, compact ? 16 : 24)
        .padding(.vertical, compact ? 12 : 20)
        .frame(minHeight: geometry.size.height)
      }
    }
  }

  private var icon: some View {
    Group {
      if let icon = preview.icon {
        Image(decorative: icon, scale: 1).resizable()
      } else {
        Image(systemName: "shippingbox").resizable().foregroundColor(.secondary)
      }
    }
    .scaledToFit()
  }

  private func compactContent(spacing: CGFloat) -> some View {
    let info = preview.metadata
    return VStack(spacing: spacing) {
      VStack(spacing: 4) {
        icon.frame(width: 56, height: 56).padding(.bottom, 2)
        Text(verbatim: info.name ?? fileName).font(.headline)
        if let package = info.packageName {
          Text(verbatim: package).font(.caption).foregroundColor(.secondary)
        }
      }
      .multilineTextAlignment(.center)
      Divider()
      VStack(spacing: 6) {
        if let version = versionText(info) { row("版本", version) }
        basicRows
      }
      if hasSDK {
        Divider()
        VStack(spacing: 6) { sdkRows(compact: true) }
      }
    }
    .font(.callout)
  }

  @ViewBuilder private var basicRows: some View {
    let info = preview.metadata
    row("文件大小", ByteCountFormatter.string(
      fromByteCount: Int64(clamping: info.fileSize), countStyle: .file))
    if !info.architectures.isEmpty {
      row("CPU 架构", info.architectures.joined(separator: ", "))
    }
    row("声明权限数", String(info.permissionCount))
  }

  private var hasSDK: Bool {
    let info = preview.metadata
    return info.minSdk != nil || info.targetSdk != nil || info.compileSdk != nil
  }

  @ViewBuilder private func sdkRows(compact: Bool) -> some View {
    let info = preview.metadata
    if let min = info.minSdk { row("最低 SDK", String(min), compact ? nil : info.minAndroid) }
    if let target = info.targetSdk { row("目标 SDK", String(target), compact ? nil : info.targetAndroid) }
    if let compile = info.compileSdk { row("编译 SDK", String(compile), compact ? nil : info.compileAndroid) }
  }

  private func row(_ label: String, _ value: String, _ android: String? = nil) -> some View {
    HStack(alignment: .firstTextBaseline, spacing: 8) {
      Text(verbatim: label).foregroundColor(.secondary).fixedSize()
      Text(verbatim: android.map { "\(value)（\($0)）" } ?? value)
        .multilineTextAlignment(.trailing)
        .frame(maxWidth: .infinity, alignment: .trailing)
    }
  }

  private var wideContent: some View {
    let info = preview.metadata
    return VStack(alignment: .leading, spacing: 20) {
      HStack(spacing: 16) {
        icon.frame(width: 72, height: 72)
        VStack(alignment: .leading, spacing: 5) {
          Text(verbatim: info.name ?? fileName).font(.title2).bold()
          if let package = info.packageName {
            Text(verbatim: package).foregroundColor(.secondary)
          }
          if let version = versionText(info) {
            Text(verbatim: "版本 \(version)").font(.callout)
          }
        }
      }
      Divider()
      HStack(alignment: .top, spacing: 18) {
        VStack(alignment: .leading, spacing: 12) {
          Text("基本信息").font(.headline)
          basicRows
        }
        if hasSDK {
          Divider()
          VStack(alignment: .leading, spacing: 12) {
            Text("Android SDK").font(.headline)
            sdkRows(compact: false)
          }
        }
      }
      .fixedSize(horizontal: false, vertical: true)
    }
  }

  private func versionText(_ info: APKMetadata) -> String? {
    guard let code = info.versionCode else { return info.versionName }
    guard let name = info.versionName else { return "编码 \(code)" }
    return "\(name)（\(code)）"
  }
}
