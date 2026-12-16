"""Handle scoped file callbacks for a fresh Grok ACP evaluation session."""

from pathlib import PurePosixPath
from threading import Lock

MAX_FILE_BYTES = 4096


class ScopedFileCallbacks:
    """Buffer approved changes until the host verifies and applies the patch."""

    def __init__(self, session_id: str, files: dict[str, str]):
        if not isinstance(session_id, str) or not session_id:
            raise ValueError("A session ID is required")
        for path, text in files.items():
            parsed = PurePosixPath(path)
            if not parsed.is_absolute() or str(parsed) != path or ".." in parsed.parts:
                raise ValueError("Assigned paths must be canonical absolute paths")
            if not isinstance(text, str):
                raise ValueError("Assigned contents must be text")
        self._session_id = session_id
        self._files = files.copy()
        self._pending: dict[str, str] = {}
        self._approved_calls: set[str] = set()
        self._written: set[tuple[str, str]] = set()
        self._closed = False
        self._lock = Lock()

    def handle(self, method: str, params: dict) -> dict:
        with self._lock:
            if self._closed:
                raise PermissionError("The file callback session is closed")
            if not isinstance(params, dict) or params.get("sessionId") != self._session_id:
                raise PermissionError("Request is outside the active session")
            if method == "session/request_permission":
                return self._approve(params)
            if method == "fs/read_text_file":
                return self._read(params)
            if method == "fs/write_text_file":
                return self._write(params)
            raise PermissionError("Operation is outside the file callback scope")

    def close(self) -> dict[str, str]:
        """Revoke unused approvals and return a copy of the buffered contents."""
        with self._lock:
            self._closed = True
            self._pending.clear()
            return self._files.copy()

    def _assigned_path(self, path: object) -> str:
        if not isinstance(path, str) or path not in self._files:
            raise PermissionError("Path is outside the assigned files")
        return path

    def _approve(self, params: dict) -> dict:
        tool = params.get("toolCall")
        if not isinstance(tool, dict) or tool.get("kind") != "edit":
            raise PermissionError("Only a scoped search_replace edit may be approved")
        meta = tool.get("_meta")
        descriptor = meta.get("x.ai/tool") if isinstance(meta, dict) else None
        raw = tool.get("rawInput")
        if (not isinstance(descriptor, dict) or descriptor.get("name") != "search_replace"
                or not isinstance(raw, dict) or raw.get("variant") != "SearchReplace"
                or raw.get("replace_all") is not False):
            raise PermissionError("Only a scoped search_replace edit may be approved")
        path = self._assigned_path(raw.get("file_path"))
        call_id = tool.get("toolCallId")
        if not isinstance(call_id, str) or not call_id or call_id in self._approved_calls:
            raise PermissionError("Tool call ID is missing or already approved")
        if path in self._pending:
            raise PermissionError("An approval is already pending for this file")

        old, new = raw.get("old_string"), raw.get("new_string")
        current = self._files[path]
        if not isinstance(old, str) or not old or current.count(old) != 1:
            raise ValueError("Edit must identify exactly one occurrence")
        if not isinstance(new, str) or new == old or len(new.encode("utf-8")) > MAX_FILE_BYTES:
            raise ValueError("Invalid replacement text")
        expected = current.replace(old, new, 1)
        if not expected or "\0" in expected or len(expected.encode("utf-8")) > MAX_FILE_BYTES:
            raise ValueError("Invalid resulting file text")
        # ACP identifies each write by session, path, and full text. Reserving
        # accepted results for the session prevents old writes matching new grants.
        if (path, expected) in self._written:
            raise PermissionError("This text was already written in this session")

        options = params.get("options")
        if not isinstance(options, list) or any(not isinstance(option, dict) for option in options):
            raise ValueError("Invalid permission options")
        option_ids = [option.get("optionId") for option in options]
        if any(not isinstance(value, str) or not value for value in option_ids):
            raise ValueError("Invalid permission option ID")
        once = [option["optionId"] for option in options if option.get("kind") == "allow_once"]
        if len(once) != 1 or len(set(option_ids)) != len(option_ids):
            raise PermissionError("Expected one unambiguous allow-once option")

        self._approved_calls.add(call_id)
        self._pending[path] = expected
        return {"outcome": {"outcome": "selected", "optionId": once[0]}}

    def _read(self, params: dict) -> dict:
        path = self._assigned_path(params.get("path"))
        line, limit = params.get("line", 1), params.get("limit")
        if type(line) is not int or line < 1 or (limit is not None and (type(limit) is not int or limit < 1)):
            raise ValueError("Invalid file line range")
        start = line - 1
        end = start + limit if limit is not None else None
        return {"content": "".join(self._files[path].splitlines(keepends=True)[start:end])}

    def _write(self, params: dict) -> dict:
        path = self._assigned_path(params.get("path"))
        if path not in self._pending:
            raise PermissionError("No unused approval for this write")
        content = params.get("content")
        if not isinstance(content, str) or content != self._pending[path]:
            raise PermissionError("Write content differs from the approved replacement")
        self._written.add((path, content))
        del self._pending[path]
        self._files[path] = content
        return {}
