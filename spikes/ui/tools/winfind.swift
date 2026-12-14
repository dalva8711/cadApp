import CoreGraphics
import Foundation
// Usage: winfind <pid> -> prints "id x y w h" for that pid's largest on-screen window
let pid = Int32(CommandLine.arguments[1])!
let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as! [[String: Any]]
var best: (Int, CGRect)? = nil
for w in list where (w[kCGWindowOwnerPID as String] as? Int32) == pid {
  let b = CGRect(dictionaryRepresentation: w[kCGWindowBounds as String] as! CFDictionary)!
  if best == nil || b.width * b.height > best!.1.width * best!.1.height { best = (w[kCGWindowNumber as String] as! Int, b) }
}
if let (id, b) = best { print(id, Int(b.minX), Int(b.minY), Int(b.width), Int(b.height)) }
