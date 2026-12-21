import AppKit
import Foundation
let app = URL(fileURLWithPath: CommandLine.arguments[1])
let root = CommandLine.arguments[2]
let config = NSWorkspace.OpenConfiguration()
config.createsNewApplicationInstance = true
config.environment = ["SKILL_MANAGER_DATA_DIR": root]
var finished = false
NSWorkspace.shared.openApplication(at: app, configuration: config) { running, error in
    if let error = error { print("ERROR: \(error)") }
    else if let running = running {
        let row: [String:Any] = ["pid": Int(running.processIdentifier), "launch_time": running.launchDate?.timeIntervalSince1970 ?? 0]
        let data = try! JSONSerialization.data(withJSONObject: row, options: [.sortedKeys])
        print(String(data: data, encoding: .utf8)!)
    }
    finished = true
}
let deadline = Date().addingTimeInterval(20)
while !finished && Date() < deadline { RunLoop.current.run(until: Date().addingTimeInterval(0.1)) }
