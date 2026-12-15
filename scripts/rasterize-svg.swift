// Rasterizes an SVG to a PNG of an exact pixel size using AppKit (no third-party tools).
// Usage: swift scripts/rasterize-svg.swift <in.svg> <size> <out.png> [<size> <out.png> ...]
import AppKit

let args = CommandLine.arguments
guard args.count >= 4, (args.count - 2) % 2 == 0 else {
    FileHandle.standardError.write(Data("usage: rasterize-svg.swift in.svg size out.png [size out.png ...]\n".utf8))
    exit(2)
}
guard let image = NSImage(contentsOf: URL(fileURLWithPath: args[1])) else {
    FileHandle.standardError.write(Data("cannot load \(args[1])\n".utf8))
    exit(1)
}
var i = 2
while i < args.count {
    guard let px = Int(args[i]), px > 0 else { exit(2) }
    let out = args[i + 1]
    guard let rep = NSBitmapImageRep(
        bitmapDataPlanes: nil, pixelsWide: px, pixelsHigh: px, bitsPerSample: 8, samplesPerPixel: 4,
        hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)
    else { exit(1) }
    rep.size = NSSize(width: px, height: px)
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
    NSGraphicsContext.current?.imageInterpolation = .high
    NSColor.clear.set()
    NSRect(x: 0, y: 0, width: px, height: px).fill(using: .copy)
    image.draw(in: NSRect(x: 0, y: 0, width: px, height: px), from: .zero, operation: .sourceOver, fraction: 1)
    NSGraphicsContext.restoreGraphicsState()
    guard let data = rep.representation(using: .png, properties: [:]) else { exit(1) }
    try data.write(to: URL(fileURLWithPath: out))
    i += 2
}
