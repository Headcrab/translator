#!/usr/bin/env python3
"""Native X11 smoke tests. Run in Xvfb through desktop-work/qa/xrun.
Only the fixture HTTP server and the X11 loopback session receive data.
"""
import http.server
import json
import os
import pathlib
import subprocess as sp
import sys
import tempfile
import threading
import time

ROOT = pathlib.Path(__file__).resolve().parents[1]
BIN = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else ROOT / "target/release/translator-rs").resolve()
PROOF = pathlib.Path(os.environ.get("TRANSLATOR_QA_PROOF", ROOT / "qa/proof"))
PROOF.mkdir(parents=True, exist_ok=True)
reqs = []
def sh(*cmd, data=None, timeout=8):
    return sp.run(cmd, input=data, stdout=sp.PIPE, stderr=sp.PIPE, check=True, timeout=timeout).stdout
def wait(fn, seconds=12):
    stop = time.monotonic() + seconds
    while time.monotonic() < stop:
        try:
            x = fn()
            if x:
                return x
        except (sp.CalledProcessError, sp.TimeoutExpired):
            pass
        time.sleep(.12)
    raise AssertionError("Timed out waiting for " + repr(fn))
def search():
    raw = sh("xdotool", "search", "--onlyvisible", "--name", "Translator Rust").strip()
    return int(raw.splitlines()[0]) if raw else 0
def send(*args):
    sh("xdotool", "key", "--clearmodifiers", *args)
def click(x, y):
    sh("xdotool", "mousemove", str(x), str(y), "click", "1")
def screenshot(name):
    sh("import", "-window", str(search()), str(PROOF / name))
def clip_out():
    return sh("xclip", "-o", "-selection", "clipboard", "-target", "UTF8_STRING", timeout=3).decode()
def put_clip(sel, text):
    # xsel detaches without keeping stdout inherited by the test.
    sh("xsel", "--" + sel, "--input", data=text.encode("utf-8"))
def visible_window(pid):
    try:
        raw = sh("xdotool", "search", "--onlyvisible", "--pid", str(pid), "--name", "Translator Rust").strip()
        return int(raw.splitlines()[0]) if raw else 0
    except sp.CalledProcessError:
        return 0
def text_of(proof):
    return proof.read_text() if proof.exists() else ""

class API(http.server.BaseHTTPRequestHandler):
    def do_POST(self):
        body = self.rfile.read(int(self.headers["Content-Length"]))
        doc = json.loads(body)
        reqs.append((self.path, doc, self.headers.get("Authorization")))
        if doc.get("stream"):
            self.send_response(200)
            self.send_header("Content-Type", "text/event-stream")
            self.end_headers()
            content = [{"choices":[{"delta":{"content":"Тестовый "}}]},
                       {"choices":[{"delta":{"content":"перевод. ✅"}}]},
                       {"choices":[{"delta":{},"finish_reason":"stop"}]}]
            for item in content:
                self.wfile.write(("data: " + json.dumps(item, ensure_ascii=False) + "\n\n").encode())
                self.wfile.flush()
                time.sleep(.08)
            self.wfile.write(b"data: [DONE]\n\n")
        else:
            data = json.dumps({"choices":[{"message":{"content":"Тестовый перевод. ✅"}}]}, ensure_ascii=False).encode()
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)
    def log_message(self, *_):
        pass

def configure(path, port, streaming):
    value = {
        "window": {"x":60, "y":50, "width":1120, "height":680},
        "providers": {"Custom": {"api_endpoint":f"http://127.0.0.1:{port}/v1", "access_token_env":"TRANSLATOR_FIXTURE_UNUSED"}},
        "models": {"available":[{"provider":"Custom","model_name":"fixture","streaming":streaming}],
                   "current":{"provider":"Custom","model_name":"fixture"}},
        "languages":{"available":["Русский"], "current":"Русский"},
        "prompts":{"available":[{"name":"Тест","text":"Переведи, сохрани эмодзи."}],
                   "current":{"name":"Тест","text":"Переведи, сохрани эмодзи."}},
        "hotkey":{"modifiers":["Ctrl","Shift"],"key":"T"},
        "theme":{"mode":"dark"},
        "behavior":{"start_minimized":False,"minimize_to_tray_on_close":False},
    }
    path.write_text(json.dumps(value, ensure_ascii=False))

def start(args, env, tag):
    log = (PROOF / f"{tag}.log").open("wb")
    start_at = time.monotonic()
    process = sp.Popen([BIN, *args], env=env, stdout=log, stderr=log)
    try:
        w = wait(lambda: visible_window(process.pid), 15)
    except Exception:
        process.terminate()
        raise AssertionError(text_of(PROOF / f"{tag}.log"))
    sh("xdotool", "windowactivate", "--sync", str(w))
    result = time.monotonic() - start_at
    time.sleep(.30)
    return process, result

def stop(p):
    if p.poll() is None:
        p.terminate()
    try:
        p.wait(timeout=3)
    except sp.TimeoutExpired:
        p.kill()
        p.wait()

def clipboard_value(expected):
    put_clip("clipboard", "NO PREVIOUS TRANSLATION")
    send("ctrl+shift+y")
    return wait(lambda: clip_out() == expected)

with tempfile.TemporaryDirectory(prefix="translator-fixtures-") as td:
    p = pathlib.Path(td)
    env = os.environ.copy()
    env.update({"HOME":td, "XDG_CONFIG_HOME":td, "LLM_TRANSLATOR_SETTINGS_FILE":str(p/"settings.json")})
    env.pop("TRANSLATOR_FIXTURE_UNUSED", None)
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), API)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    timings = []
    sample = "Überprüfe den Antrieb. Привод 🚀"
    for streaming in (False, True):
        configure(p/"settings.json", server.server_port, streaming)
        proc, duration = start([],env,"mock-stream" if streaming else "mock")
        timings.append(round(duration,3))
        try:
            put_clip("clipboard", "Старый буфер, нельзя отправлять.")
            put_clip("primary", sample)
            count = len(reqs)
            send("ctrl+shift+t")
            time.sleep(.55)
            assert len(reqs) == count, "capture must not send without Translate"
            assert clip_out()=="Старый буфер, нельзя отправлять.", "X11 PRIMARY capture changed clipboard"
            send("ctrl+Return")
            wait(lambda: len(reqs) == count+1)
            path, body, token = reqs[-1]
            assert path.endswith("/chat/completions") and body["model"]=="fixture"
            assert body["messages"][-1]["content"] == sample
            assert "Русский" in body["messages"][0]["content"]
            assert body.get("stream", False) == streaming
            assert token is None
            time.sleep(.6)
            if streaming: screenshot("02-native-local-api.png")
            assert clipboard_value("Тестовый перевод. ✅")
            # The second instance signals the first and exits instead of displaying another window.
            assert sp.run([BIN],env=env,timeout=5).returncode == 0
            wait(lambda: visible_window(proc.pid))
        finally:
            stop(proc)
    print(json.dumps({"shortcut_real_x11": True, "clipboard_unchanged_on_capture": True,
                      "http_local_normal": True, "http_local_stream": True, "single_instance_reopens": True,
                      "launch_window_s": {"normal":timings}}, ensure_ascii=False, indent=2))
    server.shutdown()
