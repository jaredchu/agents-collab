import Foundation
guard CommandLine.arguments.count == 2,
      let data = try? Data(contentsOf: URL(fileURLWithPath: CommandLine.arguments[1])),
      let report = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any],
      report["status"] as? String == "SUCCESS",
      report["num_turns"] as? Int == 0,
      (report["conversation_id"] as? String ?? "").isEmpty,
      let command = report["command"] as? [String: Any],
      command["name"] as? String == "usage",
      let details = command["data"] as? [String: Any],
      let groups = details["groups"] as? [[String: Any]] else { exit(2) }
let buckets = groups.flatMap { $0["buckets"] as? [[String: Any]] ?? [] }
let gemini = buckets.filter { ["gemini-5h", "gemini-weekly"].contains($0["id"] as? String ?? "") }
guard !gemini.isEmpty else { exit(3) }
for bucket in gemini {
    guard let remaining = bucket["remaining_fraction"] as? Double, remaining > 0, remaining <= 1 else { exit(4) }
}
print("quota=available")
