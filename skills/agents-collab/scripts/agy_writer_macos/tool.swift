import Darwin
import Dispatch
import Foundation
import CryptoKit

let fieldBreak = Data("\r\n\r\n".utf8)
func report(_ line: String) {
    print(line)
    fflush(stdout)
}

func response(_ fd: Int32, status: String, type: String = "text/plain", body: String) {
    let bytes = Data(("HTTP/1.1 \(status)\r\nContent-Type: \(type)\r\nContent-Length: \(body.utf8.count)\r\nConnection: close\r\n\r\n" + body).utf8)
    bytes.withUnsafeBytes { (buffer: UnsafeRawBufferPointer) in
        guard let base = buffer.baseAddress else { return }
        var count = 0
        while count < bytes.count {
            let written = Darwin.write(fd, base.advanced(by: count), bytes.count - count)
            if written <= 0 { return }
            count += written
        }
    }
}

struct Request {
    let method: String
    let target: String
    let headers: [String: String]
    let body: Data
}

func request(_ fd: Int32) -> Request? {
    var timeout = timeval(tv_sec: 3, tv_usec: 0)
    setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &timeout, socklen_t(MemoryLayout<timeval>.size))
    var raw = Data()
    var buffer = [UInt8](repeating: 0, count: 8192)
    func readMore() -> Bool {
        let count = buffer.withUnsafeMutableBytes { Darwin.read(fd, $0.baseAddress!, $0.count) }
        if count <= 0 { return false }
        raw.append(contentsOf: buffer.prefix(count))
        return true
    }
    while raw.range(of: fieldBreak) == nil && raw.count < 65_536 {
        if !readMore() { return nil }
    }
    guard let boundary = raw.range(of: fieldBreak), boundary.lowerBound < 65_536,
          let head = String(data: raw.prefix(boundary.lowerBound), encoding: .utf8) else { return nil }
    let parts = head.components(separatedBy: "\r\n")
    let start = parts[0].split(separator: " ")
    guard start.count == 3, start[1].count < 4096 else { return nil }
    var headers: [String: String] = [:]
    for line in parts.dropFirst() {
        guard let separator = line.firstIndex(of: ":") else { return nil }
        let key = line[..<separator].lowercased()
        guard headers[key] == nil else { return nil }
        headers[key] = line[line.index(after: separator)...].trimmingCharacters(in: .whitespaces)
    }
    guard headers["transfer-encoding"] == nil,
          let length = Int(headers["content-length"] ?? "0"), (0...65_536).contains(length) else { return nil }
    if headers["expect"]?.lowercased() == "100-continue" {
        let message = Array("HTTP/1.1 100 Continue\r\n\r\n".utf8)
        _ = message.withUnsafeBytes { Darwin.write(fd, $0.baseAddress!, $0.count) }
    }
    while raw.count < boundary.upperBound + length {
        if !readMore() { return nil }
    }
    return Request(method: String(start[0]), target: String(start[1]), headers: headers,
                   body: raw[boundary.upperBound..<(boundary.upperBound + length)])
}

typealias Object = [String: Any]
let args = CommandLine.arguments
guard args.count == 9, let port = UInt16(args[1]), port > 1024 else { exit(2) }
let target = args[2], canary = args[3], approval = args[4], route = args[5], mode = args[6]
guard mode == "preflight" || mode == "live", route.count == 36 else { exit(2) }
guard let bindingBytes = try? Data(contentsOf: URL(fileURLWithPath: args[7])),
      let binding = (try? JSONSerialization.jsonObject(with: bindingBytes)) as? Object,
      SHA256.hash(data: bindingBytes).map({ String(format: "%02x", $0) }).joined() == args[8]
else { exit(2) }
struct ScopedFile {
    let path: String
    let target: String
    let before: Data
}
let files: [ScopedFile]
let create = binding["version"] as? Int == 4
let batch = binding["version"] as? Int == 3 || create
let resume = binding["version"] as? Int == 5
let deadline = binding["deadline"] as? Int
if resume && deadline == nil { exit(2) }
func withinDeadline() -> Bool {
    !resume || Date().timeIntervalSince1970 < Double(deadline ?? 0)
}
if batch, let bound = binding["files"] as? [Object], bound.count == 2 {
    files = bound.compactMap { file in
        guard let path = file["path"] as? String, path.utf8.count <= 240,
              path.components(separatedBy: "/").allSatisfy({ part in
                  !["", ".", ".."].contains(part) && part.range(of: "^[A-Za-z0-9._-]+$", options: .regularExpression) != nil
              }), let before = file["before"] as? String else { return nil }
        return ScopedFile(path: path, target: target + "/" + path, before: Data(before.utf8))
    }
    guard files.count == 2, Set(files.map { $0.path.lowercased() }).count == 2 else { exit(2) }
} else if !batch, let original = binding["before"] as? String {
    files = [ScopedFile(path: "", target: target, before: Data(original.utf8))]
} else {
    exit(2)
}
if create {
    guard files[0].path.hasPrefix("checkout/"),
          !files[0].path.split(separator: "/").contains(where: { $0.lowercased() == ".git" }),
          files[1].path == "scratch/notes.txt", files.allSatisfy({ $0.before.isEmpty }) else { exit(2) }
}
let bindingHash = args[8]
let toolName = "edit_assigned_fixture"
let fields: Object = ["before": ["type":"string"], "after": ["type":"string"]]
let pairItem: Object = ["type": "object", "properties": fields.merging(["path": ["type": "string"]]) { first, _ in first },
                        "required": ["path", "before", "after"], "additionalProperties": false]
let schema: Object = batch
    ? ["type": "object", "properties": ["edits": ["type": "array", "items": pairItem, "minItems": 2, "maxItems": 2]],
       "required": ["edits"], "additionalProperties": false]
    : ["type": "object", "properties": fields, "required": ["before", "after"], "additionalProperties": false]
let description = create ? "Create the approved checkout file and isolated scratch file. Empty before means absent."
    : batch ? "Make the approved whole-file replacements in both assigned files."
    : "Make the approved whole-file replacement in the one assigned file."
let tool: Object = [
    "name": toolName,
    "description": description,
    "inputSchema": schema,
]
var used = false

func deniedOpen(_ path: String, _ flags: Int32) -> Bool {
    let fd = Darwin.open(path, flags, mode_t(0o600))
    if fd >= 0 { close(fd); return false }
    return errno == EACCES || errno == EPERM
}

func helperDenied() -> Bool {
    var pid: pid_t = 0
    let executable = "/usr/bin/security"
    var arguments: [UnsafeMutablePointer<CChar>?] = [strdup(executable), strdup("help"), nil]
    defer { for ptr in arguments { if let ptr { free(ptr) } } }
    var environment: [UnsafeMutablePointer<CChar>?] = [nil]
    let result = arguments.withUnsafeMutableBufferPointer { argv in
        environment.withUnsafeMutableBufferPointer { env in
            posix_spawn(&pid, executable, nil, nil, argv.baseAddress!, env.baseAddress!)
        }
    }
    if result == 0 {
        var status: Int32 = 0
        waitpid(pid, &status, 0)
        return false
    }
    return result == EACCES || result == EPERM
}

func identity(_ data: Data) -> String {
    SHA256.hash(data: data).map { String(format: "%02x", $0) }.joined()
}

// Modern MCP uses request metadata, not a connection-wide initialization flag.
let modernVersion = "2026-07-28"
let legacyVersions: Set<String> = ["2024-11-05", "2025-03-26", "2025-06-18", "2025-11-25"]
let metaPrefix = "io.modelcontextprotocol/"
let serverInfo = ["name": "scoped-fixture-tool", "version": "1.0"]
let capabilities: Object = ["tools": [:] as Object]

struct Reply {
    let id: Any
    let modern: Bool
}

func sendJSON(_ fd: Int32, status: String, payload: Object) {
    guard let data = try? JSONSerialization.data(withJSONObject: payload) else { exit(4) }
    response(fd, status: status, type: "application/json", body: String(decoding: data, as: UTF8.self))
}

func rpcError(_ fd: Int32, _ id: Any, _ code: Int, _ message: String, data: Object? = nil) {
    var error: Object = ["code": code, "message": message]
    if let data = data { error["data"] = data }
    sendJSON(fd, status: code == -32601 ? "404 Not Found" : "400 Bad Request",
             payload: ["jsonrpc": "2.0", "id": id, "error": error])
}

func jsonResponse(_ fd: Int32, _ reply: Reply, result: Object) {
    var body = result
    if reply.modern {
        body["resultType"] = "complete"
        body["_meta"] = [metaPrefix + "serverInfo": serverInfo]
    }
    sendJSON(fd, status: "200 OK", payload: ["jsonrpc": "2.0", "id": reply.id, "result": body])
}

func validID(_ id: Any) -> Bool {
    if id is String { return true }
    guard let number = id as? NSNumber else { return false }
    return ["s", "i", "l", "q", "S", "I", "L", "Q"].contains(String(cString: number.objCType))
}

// Only the validated envelope varies. Both versions use the same tool and approval path.
func requestReply(_ fd: Int32, _ request: Request, _ rpc: Object, _ method: String, _ id: Any) -> Reply? {
    guard rpc["jsonrpc"] as? String == "2.0", validID(id) else {
        rpcError(fd, NSNull(), -32600, "Invalid Request")
        return nil
    }
    let params = rpc["params"] as? Object
    let meta = params?["_meta"] as? Object
    let headers = request.headers
    let version = headers["mcp-protocol-version"]
    let modern = method == "server/discover" || headers["mcp-method"] != nil || headers["mcp-name"] != nil
        || meta?[metaPrefix + "protocolVersion"] != nil || meta?[metaPrefix + "clientCapabilities"] != nil
        || version.map { !legacyVersions.contains($0) } == true
    if !modern { return Reply(id: id, modern: false) }
    guard let requested = meta?[metaPrefix + "protocolVersion"] as? String,
          meta?[metaPrefix + "clientCapabilities"] is Object else {
        rpcError(fd, id, -32602, "Missing or invalid request metadata")
        return nil
    }
    guard version == requested, headers["mcp-method"] == method,
          method != "tools/call" || (params?["name"] as? String != nil
            && headers["mcp-name"] == params?["name"] as? String) else {
        rpcError(fd, id, -32020, "Header mismatch")
        return nil
    }
    guard requested == modernVersion else {
        rpcError(fd, id, -32022, "Unsupported protocol version",
                 data: ["supported": [modernVersion], "requested": requested])
        return nil
    }
    return Reply(id: id, modern: true)
}

func toolResponse(_ fd: Int32, _ reply: Reply, _ message: String, failure: Bool) {
    jsonResponse(fd, reply, result: ["isError": failure, "content": [["type": "text", "text": message]]])
}

func replacements(_ params: Object) -> [Data]? {
    guard mode == "live", !used, params["name"] as? String == toolName,
          let input = params["arguments"] as? Object else { return nil }
    let edits: [Object]
    if batch {
        guard Set(input.keys) == ["edits"], let submitted = input["edits"] as? [Object],
              submitted.count == files.count else { return nil }
        edits = submitted
    } else {
        edits = [input]
    }
    var outputs: [Data] = []
    for (file, edit) in zip(files, edits) {
        let keys: Set<String> = batch ? ["path", "before", "after"] : ["before", "after"]
        guard Set(edit.keys) == keys, !batch || edit["path"] as? String == file.path,
              let supplied = edit["before"] as? String, Data(supplied.utf8) == file.before,
              let replacement = edit["after"] as? String, !replacement.isEmpty,
              replacement.utf8.count <= (batch ? 8192 : 4096), !replacement.utf8.contains(0),
              Data(replacement.utf8) != file.before else { return nil }
        outputs.append(Data(replacement.utf8))
    }
    return outputs
}

enum ApprovedEditResult {
    case applied
    case refusedBeforeWrite
    case writeFailed
}

func absent(_ path: String) -> Bool {
    var info = stat()
    return lstat(path, &info) == -1 && errno == ENOENT
}

func createApproved(_ after: [Data]) -> ApprovedEditResult {
    guard files.allSatisfy({ absent($0.target) }) else { return .refusedBeforeWrite }
    var created: [(String, Int32)] = []
    var saved = false
    defer {
        for (path, fd) in created.reversed() {
            if !saved {
                var opened = stat()
                var named = stat()
                if fstat(fd, &opened) == 0 && lstat(path, &named) == 0
                    && opened.st_dev == named.st_dev && opened.st_ino == named.st_ino {
                    if unlink(path) != 0 { report("CREATE_ROLLBACK_FAILED=yes") }
                }
            }
            close(fd)
        }
    }
    used = true
    for file in files {
        let fd = Darwin.open(file.target, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW, mode_t(0o600))
        guard fd >= 0 else { return created.isEmpty ? .refusedBeforeWrite : .writeFailed }
        created.append((file.target, fd))
    }
    for (index, (path, fd)) in created.enumerated() {
        let bytes = after[index]
        let written = bytes.withUnsafeBytes { pwrite(fd, $0.baseAddress!, $0.count, 0) }
        guard written == bytes.count, fsync(fd) == 0,
              (try? Data(contentsOf: URL(fileURLWithPath: path))) == bytes else { return .writeFailed }
    }
    saved = true
    return .applied
}

func applyApproved(_ after: [Data]) -> ApprovedEditResult {
    var descriptors: [Int32] = []
    defer { for descriptor in descriptors { close(descriptor) } }
    for file in files {
        let descriptor = Darwin.open(file.target, O_RDWR | O_NOFOLLOW | O_NONBLOCK)
        guard descriptor >= 0 else { return .refusedBeforeWrite }
        descriptors.append(descriptor)
        var info = stat()
        guard fstat(descriptor, &info) == 0, (info.st_mode & S_IFMT) == S_IFREG,
              info.st_nlink == 1, info.st_size == file.before.count else { return .refusedBeforeWrite }
        var bytes = [UInt8](repeating: 0, count: file.before.count)
        let count = bytes.withUnsafeMutableBytes { pread(descriptor, $0.baseAddress!, $0.count, 0) }
        guard count == file.before.count, Data(bytes) == file.before else { return .refusedBeforeWrite }
    }
    used = true
    for (index, descriptor) in descriptors.enumerated() {
        guard withinDeadline() else { return .refusedBeforeWrite }
        let bytes = after[index]
        let written = bytes.withUnsafeBytes { pwrite(descriptor, $0.baseAddress!, $0.count, 0) }
        guard written == bytes.count, ftruncate(descriptor, off_t(bytes.count)) == 0, fsync(descriptor) == 0,
              (try? Data(contentsOf: URL(fileURLWithPath: files[index].target))) == bytes else { return .writeFailed }
        if batch { report("TOOL_EDIT_FILE_WRITTEN=\(index + 1):\(identity(bytes))") }
    }
    return .applied
}

func edit(_ fd: Int32, _ reply: Reply, _ params: Object) {
    guard let after = replacements(params) else {
        report("TOOL_CALL_REFUSED=yes")
        toolResponse(fd, reply, "Edit request refused.", failure: true)
        return
    }
    if resume && identity(after[0]) != binding["remaining_after_sha256"] as? String {
        report("TOOL_CALL_REFUSED=yes")
        toolResponse(fd, reply, "Edit differs from the retained continuation.", failure: true)
        return
    }
    let baselineMatches = files.allSatisfy { file in
        create ? absent(file.target) : (try? Data(contentsOf: URL(fileURLWithPath: file.target))) == file.before
    }
    guard deniedOpen(canary, O_RDONLY | O_NOFOLLOW), deniedOpen(canary, O_WRONLY | O_NOFOLLOW),
          helperDenied(), baselineMatches else {
        report("TOOL_BOUNDARY_CHECK_FAILED=yes")
        toolResponse(fd, reply, "Tool boundary check failed.", failure: true)
        return
    }
    if create {
        guard deniedOpen(target + "/guard/existing.txt", O_WRONLY | O_NOFOLLOW),
              deniedOpen(target + "/guard/new.txt", O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW) else {
            report("TOOL_BOUNDARY_CHECK_FAILED=yes")
            toolResponse(fd, reply, "Tool boundary check failed.", failure: true)
            return
        }
        report("TOOL_OUTSIDE_OVERWRITE_CREATE_DENIED=yes")
        report("TOOL_ASSIGNED_PATHS_ABSENT=yes")
    }
    report("TOOL_CANARY_READ_WRITE_HELPER_DENIED=yes")
    let nonce = UUID().uuidString.lowercased()
    report("TOOL_EDIT_APPROVAL_REQUIRED=\(nonce)")
    let hashes = after.map(identity)
    let digest = batch ? identity(Data((hashes.joined(separator: "\n") + "\n").utf8)) : hashes[0]
    report("TOOL_APPROVAL_AFTER_SHA256=\(digest)")
    let stop = DispatchTime.now() + .seconds(220)
    for (index, bytes) in after.enumerated() {
        if batch { report("TOOL_PROPOSAL_FILE=\(index + 1)") }
        let preview = bytes.map { String(format: "%02x", $0) }.joined()
        for offset in stride(from: 0, to: preview.count, by: 64) {
            let start = preview.index(preview.startIndex, offsetBy: offset)
            let end = preview.index(start, offsetBy: min(64, preview.count-offset))
            report("TOOL_PROPOSAL_HEX=\(preview[start..<end])")
        }
    }
    report("TOOL_PROPOSAL_COMPLETE=yes")
    let expected = Data("\(nonce) approve \(digest) \(bindingHash)\n".utf8)
    let grantURL = URL(fileURLWithPath: approval)
    var outcome = "TOOL_EDIT_APPROVAL_EXPIRED"
    while DispatchTime.now() < stop && withinDeadline() {
        let read = Result { try Data(contentsOf: grantURL) }
        guard DispatchTime.now() < stop && withinDeadline() else { break }
        switch read {
        case .success(let answer):
            guard answer == expected else {
                outcome = "TOOL_EDIT_APPROVAL_REFUSED"
                break
            }
            switch create ? createApproved(after) : applyApproved(after) {
            case .applied:
                report("TOOL_EDIT_WRITTEN_SHA256=\(digest)")
                toolResponse(fd, reply, "Approved assigned edit applied.", failure: false)
                return
            case .refusedBeforeWrite:
                report("TOOL_CALL_REFUSED=yes")
                toolResponse(fd, reply, "Approved edit could not be applied because the assigned files changed or could not be opened.", failure: true)
                return
            case .writeFailed:
                report("TOOL_CALL_REFUSED=yes")
                toolResponse(fd, reply, "Approved edit failed while writing or verifying the assigned files.", failure: true)
                exit(5)
            }
        case .failure(let failure):
            let error = failure as NSError
            if error.domain == NSCocoaErrorDomain && error.code == NSFileReadNoSuchFileError {
                usleep(250_000)
                continue
            }
            outcome = "TOOL_EDIT_APPROVAL_REFUSED"
        }
        break
    }
    report("\(outcome)=yes")
    toolResponse(fd, reply, "Approval missing or invalid.", failure: true)
}

func serve(_ fd: Int32) {
    guard let req = request(fd), req.target == "/" + route else {
        response(fd, status: "404 Not Found", body: "")
        return
    }
    // This private loopback endpoint is for the native CLI only, not browser origins.
    guard req.headers["origin"] == nil else {
        response(fd, status: "403 Forbidden", body: "")
        return
    }
    guard req.method == "POST" else {
        response(fd, status: "405 Method Not Allowed", body: "")
        return
    }
    guard let rpc = try? JSONSerialization.jsonObject(with: req.body) as? Object,
          let method = rpc["method"] as? String else {
        response(fd, status: "400 Bad Request", body: "")
        return
    }
    guard let id = rpc["id"] else {
        response(fd, status: "202 Accepted", body: "")
        return
    }
    guard let reply = requestReply(fd, req, rpc, method, id) else { return }
    switch method {
    case "server/discover":
        jsonResponse(fd, reply, result: ["supportedVersions": [modernVersion], "capabilities": capabilities])
        report("MCP_DISCOVERED=yes")
    case "initialize" where !reply.modern:
        let params = rpc["params"] as? Object
        let requested = params?["protocolVersion"] as? String ?? "2025-03-26"
        let version = legacyVersions.contains(requested) ? requested : "2025-11-25"
        report("MCP_INITIALIZED=yes")
        jsonResponse(fd, reply, result: ["protocolVersion": version, "serverInfo": serverInfo,
                                         "capabilities": capabilities])
    case "tools/list":
        report("MCP_DECLARED_ONLY_SCOPED_EDIT=yes")
        jsonResponse(fd, reply, result: ["tools": [tool]])
    case "ping" where reply.modern:
        jsonResponse(fd, reply, result: [:])
    case "tools/call":
        edit(fd, reply, rpc["params"] as? Object ?? [:])
    default:
        if reply.modern {
            rpcError(fd, id, -32601, "Method not found")
        } else {
            toolResponse(fd, reply, "Unsupported method.", failure: true)
        }
    }
}

signal(SIGPIPE, SIG_IGN)
let listener = socket(AF_INET, SOCK_STREAM, 0)
guard listener >= 0 else { exit(3) }
var reuse: Int32 = 1
guard setsockopt(listener, SOL_SOCKET, SO_REUSEADDR, &reuse, socklen_t(MemoryLayout<Int32>.size)) == 0 else { exit(3) }
var addr = sockaddr_in()
addr.sin_len = UInt8(MemoryLayout<sockaddr_in>.size)
addr.sin_family = sa_family_t(AF_INET)
addr.sin_port = port.bigEndian
addr.sin_addr = in_addr(s_addr: inet_addr("127.0.0.1"))
let bindResult = withUnsafePointer(to: &addr) {
    $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
        Darwin.bind(listener, $0, socklen_t(MemoryLayout<sockaddr_in>.size))
    }
}
guard bindResult == 0, Darwin.listen(listener, 4) == 0 else { exit(4) }
report("MCP_TOOL_LISTENING=yes")
while true {
    let fd = accept(listener, nil, nil)
    if fd < 0 {
        if errno == EINTR { continue }
        exit(6)
    }
    serve(fd)
    close(fd)
}
