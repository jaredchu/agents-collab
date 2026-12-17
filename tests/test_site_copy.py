import json
import os
from pathlib import Path
import shutil
import subprocess
import unittest

NODE = shutil.which("node")
DEFAULT_JS = Path(__file__).resolve().parents[1] / "website" / "assets" / "site.js"

HARNESS = r"""
const fs = require("fs");
const vm = require("vm");
const src = fs.readFileSync(process.env.SITE_JS_PATH, "utf8");
const mode = process.env.SCENARIO;

function makeEl(tag) {
  const listeners = {};
  return {
    tagName: tag.toUpperCase(),
    className: "",
    textContent: "",
    type: "",
    attrs: {},
    setAttribute(k, v) { this.attrs[k] = String(v); },
    addEventListener(ev, fn) { (listeners[ev] = listeners[ev] || []).push(fn); },
    click() { (listeners.click || []).forEach((fn) => fn()); },
  };
}

let statusEl = null;
let buttonEl = null;
const block = {
  querySelector(sel) {
    if (sel === "pre code") return { textContent: "echo hi" };
    if (sel === ".code-label") {
      if (mode === "missing_label") return null;
      if (mode === "empty_label") return { textContent: "" };
      return { textContent: mode === "whitespace_label" ? "   \t\n " : " Shell " };
    }
    return null;
  },
  appendChild(el) { buttonEl = el; return el; },
};
let secondButtonEl = null;
const secondBlock = {
  querySelector(sel) {
    if (sel === ".code-label") return { textContent: " Second " };
    return block.querySelector(sel);
  },
  appendChild(el) { secondButtonEl = el; return el; },
};

const pending = [];
const timers = new Map();
let nextId = 1;
const setTimer = (fn, ms) => { const id = nextId++; timers.set(id, { fn, ms }); return id; };
const clearTimer = (id) => { timers.delete(id); };

const doc = {
  body: { appendChild(el) { statusEl = el; return el; } },
  createElement: makeEl,
  querySelectorAll(sel) { return sel === ".code-block" ? (mode === "cross_block" ? [block, secondBlock] : [block]) : []; },
};
const nav = {
  clipboard: {
    writeText(text) {
      return new Promise((resolve, reject) => pending.push({ text, resolve, reject }));
    },
  },
};
const win = { isSecureContext: true, document: doc, navigator: nav, setTimeout: setTimer, clearTimeout: clearTimer };
vm.runInNewContext(src, { window: win, document: doc, navigator: nav, setTimeout: setTimer, clearTimeout: clearTimer }, { filename: "site.js" });

const flush = () => new Promise((r) => setImmediate(r));
const snap = () => ({ button: buttonEl && buttonEl.textContent, status: statusEl && statusEl.textContent });

(async () => {
  if (!buttonEl || !statusEl) throw new Error("Missing button or status element");
  if (mode === "success_then_fail") {
    buttonEl.click();
    pending[0].resolve();
    await flush();
    const afterSuccess = snap();
    buttonEl.click();
    pending[1].reject(new Error("denied"));
    await flush();
    console.log(JSON.stringify({ ariaLabel: buttonEl.attrs["aria-label"], afterSuccess, afterFailure: snap() }));
  } else if (mode === "stale_success_after_fail") {
    buttonEl.click();
    buttonEl.click();
    pending[1].reject(new Error("denied"));
    await flush();
    const afterFailure = snap();
    pending[0].resolve();
    await flush();
    console.log(JSON.stringify({ afterFailure, afterStaleSuccess: snap() }));
  } else if (mode === "cross_block") {
    const click = (el) => (el.click ? el.click() : el.listeners.click());
    click(buttonEl);
    click(secondButtonEl);
    pending[1].resolve();
    await flush();
    const afterSecond = { first: buttonEl.textContent, second: secondButtonEl.textContent, status: statusEl.textContent };
    pending[0].resolve();
    await flush();
    const afterFirst = { first: buttonEl.textContent, second: secondButtonEl.textContent, status: statusEl.textContent };
    console.log(JSON.stringify({ afterSecond, afterFirst }));
  } else if (mode === "whitespace_label" || mode === "empty_label" || mode === "missing_label") {
    buttonEl.click();
    pending[0].resolve();
    await flush();
    console.log(JSON.stringify({ ariaLabel: buttonEl.attrs["aria-label"], status: statusEl.textContent }));
  } else {
    throw new Error("Unknown scenario: " + mode);
  }
})().catch((err) => { console.error(err.stack || String(err)); process.exit(1); });
"""


@unittest.skipUnless(NODE, "node is required")
class SiteCopyTest(unittest.TestCase):
    def run_scenario(self, scenario: str) -> dict:
        source = Path(os.environ.get("AGY_SITE_JS_SOURCE") or DEFAULT_JS)
        self.assertTrue(source.is_file(), f"Missing JS source: {source}")
        env = {**os.environ, "SITE_JS_PATH": str(source), "SCENARIO": scenario}
        proc = subprocess.run([NODE, "-e", HARNESS], capture_output=True, text=True, env=env, timeout=10, check=False)
        self.assertEqual(proc.returncode, 0, f"Node failed: {proc.stderr or proc.stdout}")
        return json.loads(proc.stdout)

    def test_failed_copy_resets_copied_label_and_announces_failure(self) -> None:
        res = self.run_scenario("success_then_fail")
        self.assertEqual(res["ariaLabel"], "Copy Shell")
        self.assertEqual(res["afterSuccess"]["button"], "Copied")
        self.assertIn("Copied Shell", res["afterSuccess"]["status"])
        self.assertEqual(res["afterFailure"]["button"], "Copy")
        self.assertIn("Copy failed", res["afterFailure"]["status"])

    def test_stale_success_after_newer_failure_does_not_restore_copied(self) -> None:
        res = self.run_scenario("stale_success_after_fail")
        self.assertEqual(res["afterFailure"]["button"], "Copy")
        self.assertIn("Copy failed", res["afterFailure"]["status"])
        self.assertEqual(res["afterStaleSuccess"]["button"], "Copy")
        self.assertIn("Copy failed", res["afterStaleSuccess"]["status"])


    def test_cross_block_stale_status(self):
        data = self.run_scenario("cross_block")
        self.assertEqual(data["afterSecond"], {"first": "Copy", "second": "Copied", "status": "Copied Second to the clipboard."})
        self.assertEqual(data["afterFirst"], {"first": "Copied", "second": "Copied", "status": "Copied Second to the clipboard."})

    def test_whitespace_only_label_falls_back_to_code(self) -> None:
        res = self.run_scenario("whitespace_label")
        self.assertEqual(res["ariaLabel"], "Copy code")
        self.assertEqual(res["status"], "Copied code to the clipboard.")

    def test_empty_label_falls_back_to_code(self) -> None:
        res = self.run_scenario("empty_label")
        self.assertEqual(res["ariaLabel"], "Copy code")
        self.assertEqual(res["status"], "Copied code to the clipboard.")

    def test_missing_label_falls_back_to_code(self) -> None:
        res = self.run_scenario("missing_label")
        self.assertEqual(res["ariaLabel"], "Copy code")
        self.assertEqual(res["status"], "Copied code to the clipboard.")


if __name__ == "__main__":
    unittest.main()
