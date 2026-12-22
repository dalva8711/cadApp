// Draws the raw viewport render over the viewport rectangle of a 1440x900 @2x shell golden.
// Usage: swift scripts/compose-shell.swift <golden.png> <viewport.rgba> <out.png>
import CoreGraphics
import Foundation
import ImageIO

let args = CommandLine.arguments
func die(_ why: String) -> Never { FileHandle.standardError.write(Data((why + "\n").utf8)); exit(1) }
guard args.count == 4 else { die("usage: compose-shell <golden.png> <viewport.rgba> <out.png>") }
// Viewport rectangle in pixels: the sidebar is 240 pt, the inspector 280, the toolbar 52, the timeline 96.
let (x, y, w, h) = (480, 104, 1840, 1504)
let url = { (path: String) in URL(fileURLWithPath: path) as CFURL }
guard let source = CGImageSourceCreateWithURL(url(args[1]), nil),
    let shell = CGImageSourceCreateImageAtIndex(source, 0, nil),
    shell.width == 2880, shell.height == 1800
else { die("\(args[1]) is not a 2880x1800 image") }
guard let raw = FileManager.default.contents(atPath: args[2]), raw.count == w * h * 4,
    let provider = CGDataProvider(data: raw as CFData),
    let space = CGColorSpace(name: CGColorSpace.sRGB)
else { die("\(args[2]) is not \(w)x\(h) RGBA") }
let info = CGBitmapInfo(rawValue: CGImageAlphaInfo.noneSkipLast.rawValue)
guard
    let viewport = CGImage(
        width: w, height: h, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: w * 4,
        space: space, bitmapInfo: info, provider: provider, decode: nil, shouldInterpolate: false,
        intent: .defaultIntent),
    let context = CGContext(
        data: nil, width: 2880, height: 1800, bitsPerComponent: 8, bytesPerRow: 0, space: space,
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
else { die("no bitmap context") }
context.draw(shell, in: CGRect(x: 0, y: 0, width: 2880, height: 1800))
context.draw(viewport, in: CGRect(x: x, y: 1800 - y - h, width: w, height: h))
guard let image = context.makeImage(),
    let out = CGImageDestinationCreateWithURL(url(args[3]), "public.png" as CFString, 1, nil)
else { die("no output") }
CGImageDestinationAddImage(out, image, nil)
guard CGImageDestinationFinalize(out) else { die("could not write \(args[3])") }
