import Foundation
import CoreGraphics
let pid = Int(CommandLine.arguments[1])!
let all = CGWindowListCopyWindowInfo(.optionOnScreenOnly, kCGNullWindowID) as? [[String: Any]] ?? []
let chosen = all.filter { ($0[kCGWindowOwnerPID as String] as? Int) == pid }
let windows = chosen.map { ["window_id": $0[kCGWindowNumber as String] ?? 0, "title": $0[kCGWindowName as String] ?? ""] }
let data = try JSONSerialization.data(withJSONObject: windows, options: [.sortedKeys])
print(String(data: data, encoding: .utf8)!)
