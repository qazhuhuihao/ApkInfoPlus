import CoreGraphics

/// 与 apk_preview 返回的 UTF-8 JSON 对应。可选字段缺失时不编造默认值。
struct APKMetadata: Decodable, Equatable {
  let name: String?
  let packageName: String?
  let versionCode: Int64?
  let versionName: String?
  let minSdk: Int64?
  let targetSdk: Int64?
  let compileSdk: Int64?
  let minAndroid: String?
  let targetAndroid: String?
  let compileAndroid: String?
  let fileSize: UInt64
  let architectures: [String]
  let permissionCount: Int
}

struct APKPreview {
  let metadata: APKMetadata
  let icon: CGImage?
}
