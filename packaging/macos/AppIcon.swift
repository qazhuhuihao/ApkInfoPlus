import CoreGraphics
import Foundation
import ImageIO

let source = URL(fileURLWithPath: CommandLine.arguments[1])
let output = URL(fileURLWithPath: CommandLine.arguments[2])
guard let input = CGImageSourceCreateWithURL(source as CFURL, nil),
  let icon = CGImageSourceCreateImageAtIndex(input, 0, nil)
else {
  fatalError("无法读取应用图标")
}
let inset = [16: 1, 32: 2, 64: 6, 128: 12, 256: 25, 512: 50, 1024: 100]
for size in [16, 32, 128, 256, 512] {
  for scale in [1, 2] {
    let pixels = size * scale
    let pad = inset[pixels]!
    let side = pixels - 2 * pad
    let suffix = scale == 2 ? "@2x" : ""
    let file = output.appendingPathComponent("icon_\(size)x\(size)\(suffix).png")
    guard
      let context = CGContext(
        data: nil, width: pixels, height: pixels,
        bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpaceCreateDeviceRGB(),
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue),
      let dest = CGImageDestinationCreateWithURL(file as CFURL, "public.png" as CFString, 1, nil)
    else { fatalError("无法创建图标画布") }
    context.clear(CGRect(x: 0, y: 0, width: pixels, height: pixels))
    context.interpolationQuality = .high
    context.draw(icon, in: CGRect(x: pad, y: pad, width: side, height: side))
    CGImageDestinationAddImage(dest, context.makeImage()!, nil)
    guard CGImageDestinationFinalize(dest) else { fatalError("图标写入失败") }
  }
}
