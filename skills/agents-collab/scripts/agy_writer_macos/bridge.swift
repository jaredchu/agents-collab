import CryptoKit
import Darwin
import Foundation
import Dispatch

typealias Object = [String: Any]
struct TrialFailure: Error { let check: String }
func require(_ condition: Bool, _ check: String) throws {
    if !condition { throw TrialFailure(check: check) }
}
func line(_ value: String) { print(value); fflush(stdout) }
func identity(_ data: Data) -> String {
    SHA256.hash(data: data).map { String(format: "%02x", $0) }.joined()
}

func scopedFiles(_ binding: Object) throws -> [Object] {
    let version = binding["version"] as? Int
    if version == 2 || version == 5, let before = binding["before"] as? String {
        return [["before": before, "before_sha256": binding["before_sha256"] ?? ""]]
    }
    guard version == 3 || version == 4, let files = binding["files"] as? [Object], files.count == 2,
          files.allSatisfy({ file in
              guard let path = file["path"] as? String, path.utf8.count <= 240 else { return false }
              return path.components(separatedBy: "/").allSatisfy { component in
                  !["", ".", ".."].contains(component) && component.utf8.allSatisfy {
                      (48...57).contains($0) || (65...90).contains($0) || (97...122).contains($0)
                          || [45, 46, 95].contains($0)
                  }
              }
          }), Set(files.compactMap { ($0["path"] as? String)?.lowercased() }).count == 2
    else { throw TrialFailure(check: "unsupported_guest_binding") }
    if version == 4 {
        guard let checkout = files[0]["path"] as? String, checkout.hasPrefix("checkout/"),
              !checkout.split(separator: "/").contains(where: { $0.lowercased() == ".git" }),
              files[1]["path"] as? String == "scratch/notes.txt",
              files.allSatisfy({ $0["before"] as? String == "" &&
                  $0["before_sha256"] as? String == identity(Data()) }) else {
            throw TrialFailure(check: "unsupported_guest_creation_binding")
        }
    }
    return files
}

final class Cancellation: @unchecked Sendable {
    private let lock = NSLock()
    private var stopped = false

    func request() {
        lock.lock()
        stopped = true
        lock.unlock()
    }

    var requested: Bool {
        lock.lock()
        defer { lock.unlock() }
        return stopped
    }
}

final class Bridge {
    private static let captureLimit = 512 * 1024
    private let cancellation: Cancellation
    private var captureBytes = 0
    let process = Process()
    let input = Pipe()
    let output = Pipe()
    let transcript: FileHandle
    let endpoint: String
    let binding: Object
    let childReceipt: URL
    let childPid: URL
    let files: [Object]
    var buffer = Data()
    var serial = 0
    var session = ""
    var completed = false

    func scopedDigest(_ name: String, _ raw: Any?) -> String? {
        guard name == "call_mcp_tool", let input = raw as? Object,
              Set(input.keys) == ["Arguments","ServerName","ToolName"],
              input["ServerName"] as? String == "scoped_fixture",
              input["ToolName"] as? String == "edit_assigned_fixture",
              let args = input["Arguments"] as? Object else { return nil }
        let batch = files.count == 2
        let edits: [Object]
        if batch {
            guard Set(args.keys) == ["edits"], let submitted = args["edits"] as? [Object],
                  submitted.count == files.count else { return nil }
            edits = submitted
        } else {
            edits = [args]
        }
        var hashes: [String] = []
        for (edit, file) in zip(edits, files) {
            let keys: Set<String> = batch ? ["path", "before", "after"] : ["before", "after"]
            guard Set(edit.keys) == keys,
                  !batch || (edit["path"] as? String) == (file["path"] as? String),
                  let before = file["before"] as? String,
                  let supplied = edit["before"] as? String, supplied.utf8.elementsEqual(before.utf8),
                  let after = edit["after"] as? String, !after.isEmpty, !after.utf8.elementsEqual(before.utf8),
                  after.utf8.count <= (batch ? 8192 : 4096), !after.utf8.contains(0) else { return nil }
            hashes.append(identity(Data(after.utf8)))
        }
        return batch ? identity(Data((hashes.joined(separator: "\n") + "\n").utf8)) : hashes[0]
    }

    init(cli: String, sandbox: String, root: String, endpoint: String, bindingPath: String,
         cancellation: Cancellation) throws {
        self.endpoint = endpoint
        self.cancellation = cancellation
        let bytes = try Data(contentsOf: URL(fileURLWithPath: bindingPath))
        guard let binding = try JSONSerialization.jsonObject(with: bytes) as? Object else {
            throw TrialFailure(check: "invalid_launch_binding")
        }
        self.binding = binding
        self.files = try scopedFiles(binding)
        self.childReceipt = URL(fileURLWithPath: root + "/receipts/child.json")
        self.childPid = URL(fileURLWithPath: root + "/receipts/child.pid")
        let receipts = root + "/receipts"
        let transcriptPath = receipts + "/acp.jsonl"
        try Data().write(to: URL(fileURLWithPath: transcriptPath), options: .withoutOverwriting)
        transcript = try FileHandle(forWritingTo: URL(fileURLWithPath: transcriptPath))
        let errors = receipts + "/agy.stderr"
        try Data().write(to: URL(fileURLWithPath: errors), options: .withoutOverwriting)
        process.executableURL = URL(fileURLWithPath: "/usr/bin/sandbox-exec")
        process.arguments = ["-f", sandbox, cli, "acp", "--disable-telemetry",
                             "--log-file", root + "/runtime/agy.log",
                             "--agent", "agents-collab-scoped-writer",
                             "--include-default-customizations=false"]
        process.currentDirectoryURL = URL(fileURLWithPath: root + "/workspace")
        process.environment = ["HOME": NSHomeDirectory(), "PATH": "/usr/bin:/bin:/usr/sbin:/sbin",
                               "TMPDIR": root + "/runtime", "LC_ALL": "en_US.UTF-8"]
        process.standardInput = input
        process.standardOutput = output
        process.standardError = try FileHandle(forWritingTo: URL(fileURLWithPath: errors))
    }

    func start() throws {
        try require(!cancellation.requested, "supervisor_cancelled")
        try process.run()
        do {
            try Data("\(process.processIdentifier)\n".utf8).write(to: childPid, options: .withoutOverwriting)
            try input.fileHandleForReading.close()
            try output.fileHandleForWriting.close()
        } catch {
            abort()
            throw error
        }
    }

    func abort() {
        try? input.fileHandleForWriting.close()
        if process.isRunning { process.terminate() }
        let deadline = Date().addingTimeInterval(2)
        while process.isRunning && Date() < deadline { Thread.sleep(forTimeInterval: 0.025) }
        if process.isRunning { Darwin.kill(process.processIdentifier, SIGKILL) }
        process.waitUntilExit()
        try? transcript.close()
    }

    func finish() throws {
        let pid = process.processIdentifier
        try input.fileHandleForWriting.close()
        let deadline = Date().addingTimeInterval(8)
        try require(buffer.isEmpty, "trailing_acp_output")
        try require(!readMore(until: deadline), "trailing_acp_output")
        while process.isRunning && Date() < deadline {
            try require(!cancellation.requested, "supervisor_cancelled")
            Thread.sleep(forTimeInterval: 0.025)
        }
        try require(!process.isRunning && !cancellation.requested, "child_exit_not_observed")
        process.waitUntilExit()
        try transcript.close()
        try require(process.terminationReason == .exit && process.terminationStatus == 0, "child_exit_not_zero")
        let receipt: Object = ["pid": pid, "termination": "exit", "exit_code": process.terminationStatus,
                               "stdout_eof": true]
        let data = try JSONSerialization.data(withJSONObject: receipt, options: [.sortedKeys])
        try data.write(to: childReceipt, options: .withoutOverwriting)
    }

    func save(_ object: Object, direction: String) throws {
        var data = try JSONSerialization.data(withJSONObject: ["direction": direction, "message": object], options: [.sortedKeys])
        data.append(10)
        captureBytes += data.count
        try require(captureBytes <= Self.captureLimit, "acp_capture_limit")
        try transcript.write(contentsOf: data)
    }

    func send(_ object: Object) throws {
        try save(object, direction: "host_to_agy")
        var data = try JSONSerialization.data(withJSONObject: object, options: [.sortedKeys])
        data.append(10)
        try input.fileHandleForWriting.write(contentsOf: data)
    }

    private func readMore(until deadline: Date) throws -> Bool {
        let fd = output.fileHandleForReading.fileDescriptor
        while Date() < deadline {
            try require(!cancellation.requested, "supervisor_cancelled")
            var pollfd = pollfd(fd: fd, events: Int16(POLLIN), revents: 0)
            let ready = Darwin.poll(&pollfd, 1, 100)
            if ready < 0 && errno == EINTR { continue }
            try require(ready >= 0, "poll_failed")
            if ready == 0 { continue }
            var bytes = [UInt8](repeating: 0, count: 8192)
            let count = bytes.withUnsafeMutableBytes { Darwin.read(fd, $0.baseAddress!, $0.count) }
            if count < 0 && errno == EINTR { continue }
            try require(count >= 0, "agy_read_failed")
            if count == 0 { return false }
            buffer.append(contentsOf: bytes.prefix(count))
            try require(buffer.count <= Self.captureLimit, "acp_buffer_limit")
            return true
        }
        throw TrialFailure(check: "agy_rpc_timeout")
    }

    func receive(_ deadline: Date) throws -> Object {
        while true {
            try require(!cancellation.requested, "supervisor_cancelled")
            if let end = buffer.firstIndex(of: 10) {
                let bytes = buffer.prefix(upTo: end)
                let next = try JSONSerialization.jsonObject(with: bytes) as? Object
                buffer.removeSubrange(...end)
                guard let message = next else { throw TrialFailure(check: "invalid_rpc_message") }
                try save(message, direction: "agy_to_host")
                return message
            }
            try require(readMore(until: deadline), "agy_stream_closed")
        }
    }

    func request(_ method: String, _ parameters: Object, timeout: TimeInterval = 35) throws -> Object {
        try require(!cancellation.requested, "supervisor_cancelled")
        var pending = pollfd(fd: output.fileHandleForReading.fileDescriptor,
                             events: Int16(POLLIN), revents: 0)
        let ready = Darwin.poll(&pending, 1, 0)
        try require(ready >= 0, "poll_failed")
        try require(buffer.isEmpty && ready == 0, "unexpected_input_before_request")
        serial += 1
        let id = serial
        try send(["jsonrpc": "2.0", "id": id, "method": method, "params": parameters])
        if method == "session/prompt" { line("MODEL_PROMPTS_SENT=1") }
        let deadline = Date().addingTimeInterval(timeout)
        while Date() < deadline {
            let message = try receive(deadline)
            try require(message["jsonrpc"] as? String == "2.0" && message["error"] == nil, "invalid_rpc_envelope")
            if message["method"] != nil {
                try require(message["id"] == nil && message["method"] as? String == "session/update", "unexpected_client_callback")
                try require(method == "session/prompt", "unexpected_pre_prompt_update")
                try observe(message["params"] as? Object ?? [:])
                continue
            }
            guard message["id"] as? Int == id else { throw TrialFailure(check: "unexpected_rpc_id") }
            guard let result = message["result"] as? Object else { throw TrialFailure(check: "\(method)_rejected") }
            return result
        }
        throw TrialFailure(check: "request_deadline")
    }

    private var activeEdit: (id: String, digest: String)?

    func observe(_ params: Object) throws {
        try require(params["sessionId"] as? String == session && !session.isEmpty, "unexpected_update_session")
        guard let update = params["update"] as? Object,
              let kind = update["sessionUpdate"] as? String else {
            throw TrialFailure(check: "invalid_update")
        }
        switch kind {
        case "tool_call", "tool_call_update":
            guard let id = update["toolCallId"] as? String, !id.isEmpty,
                  id.utf8.allSatisfy({ (32...126).contains($0) }),
                  let name = update["name"] as? String,
                  let digest = scopedDigest(name, update["rawInput"]) else {
                throw TrialFailure(check: "unexpected_tool_or_mcp_arguments")
            }
            if kind == "tool_call" {
                try require(activeEdit == nil && update["status"] as? String == "in_progress", "unexpected_tool_start")
                activeEdit = (id, digest)
                line("LIVE_TOOL_NAME=\(name)")
                line("ACP_TOOL_CALL_ID=\(id)")
                line("ACP_PROPOSAL_SHA256=\(digest)")
            } else {
                try require(activeEdit?.id == id && activeEdit?.digest == digest
                    && !completed && update["status"] as? String == "completed"
                    && update["rawOutput"] as? String == "Approved assigned edit applied.", "unexpected_tool_completion")
                completed = true
            }
        case "config_option_update":
            try require(config(update, "model")?["currentValue"] as? String == "gemini-4-neon"
                && config(update, "thought_level")?["currentValue"] as? String == "medium", "unexpected_model_or_effort")
        case "available_commands_update", "usage_update", "session_info_update", "agent_message_chunk", "agent_thought_chunk":
            break
        default:
            throw TrialFailure(check: "unexpected_session_update")
        }
    }

    func config(_ result: Object, _ id: String) -> Object? {
        let matches = (result["configOptions"] as? [Object])?.filter { $0["id"] as? String == id }
        return matches?.count == 1 ? matches?.first : nil
    }

    func selections(_ option: Object) -> [String] {
        (option["options"] as? [Object] ?? []).flatMap { item -> [String] in
            if let value = item["value"] as? String { return [value] }
            return (item["options"] as? [Object] ?? []).compactMap { $0["value"] as? String }
        }
    }

    func run(workspace: String, preflight: Bool) throws {
        let initResponse = try request("initialize", ["protocolVersion": 1, "clientCapabilities":
            ["fs": ["readTextFile": false, "writeTextFile": false], "terminal": false],
            "clientInfo": ["name": "agents-collab-supervised", "version": "1"]])
        let agent = initResponse["agentInfo"] as? Object
        try require(initResponse["protocolVersion"] as? Int == 1
            && agent?["name"] as? String == "Antigravity ACP Server"
            && agent?["version"] as? String == "1.5.30", "unqualified_acp_initialization")
        var setup = try request("session/new", ["cwd": workspace, "mcpServers": [["type": "http", "name": "scoped_fixture", "url": endpoint, "headers": []]]], timeout: 70)
        guard let sessionId = setup["sessionId"] as? String,
              UUID(uuidString: sessionId)?.uuidString.lowercased() == sessionId else {
            throw TrialFailure(check: "no_session_id")
        }
        session = sessionId
        guard let availableModel = config(setup, "model"), selections(availableModel).contains("gemini-4-neon") else {
            throw TrialFailure(check: "neon_not_available")
        }
        if availableModel["currentValue"] as? String != "gemini-4-neon" {
            setup = try request("session/set_config_option", ["sessionId": session, "configId": "model", "value": "gemini-4-neon"])
            try require(config(setup, "model")?["currentValue"] as? String == "gemini-4-neon", "model_not_applied")
        }
        guard let thought = config(setup, "thought_level"), selections(thought).contains("medium") else {
            throw TrialFailure(check: "medium_effort_unavailable")
        }
        setup = try request("session/set_config_option", ["sessionId": session, "configId": "thought_level", "value": "medium"])
        try require(config(setup, "model")?["currentValue"] as? String == "gemini-4-neon", "model_not_applied")
        try require(config(setup, "thought_level")?["currentValue"] as? String == "medium", "effort_not_applied")
        line("NEON_MEDIUM_READY=yes")
        if preflight { line("MODEL_PROMPTS_SENT=0"); return }
        guard let message = binding["prompt"] as? String else { throw TrialFailure(check: "missing_bound_prompt") }
        line("ACP_SESSION_ID=\(session)")
        line("ACP_CHILD_PID=\(process.processIdentifier)")
        let result = try request("session/prompt", ["sessionId": session, "prompt": [["type":"text","text":message]]], timeout: 285)
        try require(result["stopReason"] as? String == "end_turn", "model_turn_not_completed")
        try require(activeEdit != nil && completed, "scoped_tool_not_completed")
        line("TURN_COMPLETED=yes")

    }
}

func verifyBundle(_ args: [String]) throws {
    let data = try Data(contentsOf: URL(fileURLWithPath: args[2]))
    guard identity(data) == args[3], let binding = try JSONSerialization.jsonObject(with: data) as? Object,
          binding["checks"] as? [String] == ["sandbox-boundary"]
    else { throw TrialFailure(check: "unsupported_guest_binding") }
    let files = try scopedFiles(binding)
    let batch = files.count == 2
    if binding["version"] as? Int == 4 {
        line("CREATE_WITH_SCRATCH")
        for file in files { line(file["path"] as! String) }
        return
    }
    for (index, file) in files.enumerated() {
        let baseline = URL(fileURLWithPath: args[4])
        let input = batch ? baseline.deletingLastPathComponent().appendingPathComponent("before-\(index + 1).txt") : baseline
        let beforeBytes = try Data(contentsOf: input)
        try require((file["before"] as? String).map { Data($0.utf8) } == beforeBytes
                    && identity(beforeBytes) == file["before_sha256"] as? String,
                    "before_file_differs_from_binding")
    }
    if batch {
        for file in files { line(file["path"] as! String) }
    }
    if binding["version"] as? Int == 5 {
        let saved = URL(fileURLWithPath: args[4]).deletingLastPathComponent().appendingPathComponent("preserved.txt")
        let savedBytes = try Data(contentsOf: saved)
        guard let deadline = binding["deadline"] as? Int, Date().timeIntervalSince1970 < Double(deadline),
              identity(savedBytes) == binding["preserved_sha256"] as? String,
              let after = binding["remaining_after_sha256"] as? String,
              after.range(of: "^[0-9a-f]{64}$", options: .regularExpression) != nil
        else { throw TrialFailure(check: "invalid_or_expired_continuation_bundle") }
        line("RESUME \(deadline) \(identity(savedBytes))")
    }
}

do {
    let args = CommandLine.arguments
    if args.count == 5 && args[1] == "verify-bundle" {
        try verifyBundle(args)
        exit(0)
    }
    guard args.count == 6 else { exit(2) }
    signal(SIGPIPE, SIG_IGN)
    signal(SIGTERM, SIG_IGN)
    signal(SIGINT, SIG_IGN)
    let cancellation = Cancellation()
    let termination = DispatchSource.makeSignalSource(signal: SIGTERM, queue: .global())
    let interrupt = DispatchSource.makeSignalSource(signal: SIGINT, queue: .global())
    termination.setEventHandler { cancellation.request() }
    interrupt.setEventHandler { cancellation.request() }
    termination.resume()
    interrupt.resume()
    defer { termination.cancel(); interrupt.cancel() }

    let bridge = try Bridge(cli: args[1], sandbox: args[2], root: args[3], endpoint: args[4],
                            bindingPath: args[5], cancellation: cancellation)
    try bridge.start()
    do {
        try bridge.run(workspace: args[3] + "/workspace", preflight: false)
        try bridge.finish()
    } catch {
        bridge.abort()
        throw error
    }
} catch let failure as TrialFailure {
    line("BRIDGE_STOP=\(failure.check)")
    exit(3)
} catch {
    line("BRIDGE_STOP=local_io_or_parse_failure")
    exit(4)
}
