#!/usr/bin/env python3
"""Drive the actual GTK executable on a disposable X11 desktop with a local HTTP fixture.
See README.md. Never run with a real user's display, keyboard, profile or clipboard.
"""
import hashlib
import http.server
import json
import os
import pathlib
import subprocess as sp
import sys
import tempfile
import threading
import time

if os.environ.get("TRANSLATOR_ISOLATED_X11") != "1":
    sys.exit("Run only with TRANSLATOR_ISOLATED_X11=1 inside a disposable Xvfb session.")
root = pathlib.Path(__file__).resolve().parents[1]
binary = pathlib.Path(sys.argv[1] if len(sys.argv)>1 else root/"target/release/translator-rs").resolve()
proof = pathlib.Path(sys.argv[2] if len(sys.argv)>2 else root/"target/proof").resolve()
proof.mkdir(parents=True, exist_ok=True)
print(binary.name, hashlib.sha256(binary.read_bytes()).hexdigest(), flush=True)
events = []
secret = "ui-test-not-a-real-key"
sample = "Überprüfe den Antrieb. Привод 🚀"
expected = "Тестовый перевод. ✅"

def run(*args, data=None):
    return sp.run([str(a) for a in args], input=data, stdout=sp.PIPE, stderr=sp.PIPE,
                  check=True, timeout=5).stdout.decode().strip()

def wait(test, label, seconds=7):
    limit = time.monotonic() + seconds
    while time.monotonic() < limit:
        try:
            answer = test()
            if answer:
                return answer
        except (sp.CalledProcessError, sp.TimeoutExpired, FileNotFoundError, IndexError):
            pass
        time.sleep(.08)
    raise AssertionError("Timeout: " + label)

def visible(name="^Translator Rust"):
    try:
        return run("xdotool", "search", "--onlyvisible", "--name", name).splitlines()[0]
    except (sp.CalledProcessError, IndexError):
        return ""

def active():
    return run("xdotool", "getactivewindow")

def focus(name):
    wait(lambda: run("xdotool", "getactivewindow", "getwindowname").startswith(name),
        "window " + name)
    time.sleep(.15)
    return active()

def capture(name):
    run("xdotool", "mousemove", "2", "2")
    time.sleep(.33)
    run("import", "-window", active(), proof/(name + ".png"))

def key(*combo):
    run("xdotool", "key", "--clearmodifiers", *combo)
    time.sleep(.12)

def click(x, y):
    run("xdotool", "mousemove", "--window", active(), x, y, "click", "1")
    time.sleep(.16)

def confirm_right():
    geom = run("xdotool", "getwindowgeometry", "--shell", active())
    geo = {k:int(v) for k,v in (line.split("=") for line in geom.splitlines())}
    click(geo["WIDTH"]-58,geo["HEIGHT"]-23)

def clip(value, selection="clipboard"):
    run("xsel", "--" + selection, "--input", data=value.encode())

def read():
    return run("xclip", "-o", "-selection", "clipboard", "-target", "UTF8_STRING")

def paste(text):
    clip(text)
    key("ctrl+a", "ctrl+v")

def copy_result(value, hide=False):
    clip("no prior translation")
    key("ctrl+shift+y" if hide else "ctrl+shift+c")
    wait(lambda: read() == value, "clipboard " + value)

def stop(process):
    if process.poll() is None:
        process.terminate()
        try:
            process.wait(timeout=2)
        except sp.TimeoutExpired:
            process.kill()
            process.wait()

class Fixture(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        events.append((self.path, None, self.headers.get("Authorization")))
        rows = [{"id":"fixture-next"}, {"id":"fixture-two"}, {"id":"fixture-next"}]
        self.send(json.dumps({"data":rows}).encode())

    def send(self, data):
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_POST(self):
        doc = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        events.append((self.path, doc, self.headers.get("Authorization")))
        if not doc.get("stream"):
            return self.send(json.dumps({"choices":[{"message":{"content":expected}}]}).encode())
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()
        stalled = doc["messages"][-1]["content"] == "CANCEL"
        try:
            for token in ["Тестовый ", "перевод. ✅"]:
                payload = {"choices":[{"delta":{"content":token}}]}
                self.wfile.write(("data: " + json.dumps(payload) + "\n\n").encode())
                self.wfile.flush()
                time.sleep(1.6 if stalled else .12)
            self.wfile.write(b"data: [DONE]\n\n")
        except (ConnectionResetError, BrokenPipeError):
            pass

    def log_message(self, *_):
        pass

def config(path, endpoint, streaming):
    data = {
        "window":{"x":70,"y":65,"width":1100,"height":675},
        "settings_window":{"x":110,"y":90,"width":900,"height":660},
        "providers":{"Custom":{"api_endpoint":endpoint, "access_token_env":"TRANSLATOR_TEST_KEY"}},
        "models":{"available":[{"provider":"Custom","model_name":"fixture","streaming":streaming}],
                  "current":{"provider":"Custom","model_name":"fixture"}},
        "languages":{"available":["Русский","English"],"current":"Русский"},
        "prompts":{"available":[{"name":"Тест","text":"Переведи на {language}."}],
                   "current":{"name":"Тест","text":"Переведи на {language}."}},
        "hotkey":{"modifiers":["ctrl","shift"],"key":"T"},
        "behavior":{"start_minimized":False,"minimize_to_tray_on_close":False},
        "theme":{"mode":"dark" if streaming else "system"},
        "font":{"family":"Arial","size":12},
    }
    path.write_text(json.dumps(data, ensure_ascii=False))

def launch(td, args=()):
    path = td / "settings.json"
    env = {k:v for k,v in os.environ.items() if k in
        {"DISPLAY","XAUTHORITY","LANG","LC_ALL","PATH","XDG_SESSION_TYPE","XDG_RUNTIME_DIR","LD_LIBRARY_PATH"}}
    env.update({"HOME":str(td),"XDG_CONFIG_HOME":str(td),"XDG_CACHE_HOME":str(td),
                "GDK_BACKEND":"x11","GSETTINGS_BACKEND":"memory","NO_AT_BRIDGE":"1",
                "LLM_TRANSLATOR_SETTINGS_FILE":str(path)})
    log = (proof/"gtk-events.log").open("ab")
    p = sp.Popen([binary,"--debug",*args], cwd=td, env=env, stdout=log, stderr=log)
    win = wait(visible, "main")
    run("xdotool", "windowactivate", "--sync", win)
    time.sleep(.38)
    return p, win, env

def test_demo(td):
    p, win, _ = launch(td, ("--demo",))
    try:
        key("ctrl+Return")
        time.sleep(.65)
        capture("native-demo")
        copy_result("Новая панель управления готова к испытаниям. Прежде чем перезапускать насос, убедитесь, что аварийный сигнал квитирован.")
        key("F1")
        focus("О программе")
        capture("native-about")
        key("Escape")
        focus("Translator Rust")
        readback = (proof/"gtk-events.log").read_text()
        assert "[GTK AboutDialog] 0.2.0 https://github.com/Headcrab/translator" in readback
        for w,h in [(580,550), (1350,820)]:
            run("xdotool","windowsize",win,w,h)
            capture(f"native-{w}")
            size = run("xdotool","getwindowgeometry","--shell",win)
            assert f"WIDTH={w}" in size and f"HEIGHT={h}" in size, size
        key("ctrl+q")
        assert p.wait(timeout=3) == 0
        assert not (td/"settings.json").exists()
        print("PASS demo, GTK About version & URL, resize, clipboard, no profile write", flush=True)
    finally:
        stop(p)

def test_network(td, endpoint, stream):
    config(td/"settings.json",endpoint,stream)
    p, win, env = launch(td)
    try:
        old = "This clipboard must not be submitted."
        clip(old)
        clip(sample,"primary")
        count = len(events)
        key("ctrl+shift+t")
        time.sleep(.56)
        assert len(events) == count, "hotkey unexpectedly sent a request"
        assert read() == old
        key("ctrl+Return")
        wait(lambda:len(events)==count+1, "HTTP translation")
        path, doc, token = events[-1]
        assert path == "/v1/chat/completions" and doc["model"]=="fixture"
        assert doc["messages"][-1]["content"] == sample, doc
        assert "Русский" in doc["messages"][0]["content"]
        assert doc.get("stream", False) == stream and token is None
        time.sleep(.58)
        capture("native-stream" if stream else "native-regular")
        copy_result(expected, True)
        wait(lambda:not visible(),"copy and hide")
        assert sp.run([binary],cwd=td,env=env,timeout=4).returncode == 0
        wait(visible,"singleton reopen")
        focus("Translator Rust")
        if stream:
            paste("CANCEL")
            key("ctrl+Return")
            wait(lambda:len(events)==count+2,"start cancellable stream")
            time.sleep(.23)
            key("Escape")
            capture("native-cancelled")
            copy_result("Тестовый")
            paste(sample)
            key("ctrl+Return")
            wait(lambda:len(events)==count+3,"restart after cancellation")
            time.sleep(.58)
            copy_result(expected)
        key("ctrl+q")
        assert p.wait(timeout=4) == 0
        print("PASS X11 selection preserved clipboard, no implicit send, loopback",
              "SSE + cancellation + restart" if stream else "regular JSON", "and singleton reopening",flush=True)
    except Exception:
        capture("network-failure")
        raise
    finally:
        stop(p)

def test_settings(td, endpoint):
    profile = td/"settings.json"
    config(profile, endpoint, True)
    p, win, env = launch(td)
    get = lambda: json.loads(profile.read_text())
    try:
        before = len(events)
        key("ctrl+comma")
        focus("Настройки")
        key("ctrl+n")
        focus("Новая модель")
        key("ctrl+k")
        focus("Каталог")
        wait(lambda:len(events)>before,"provider catalog")
        assert events[-1] == ("/v1/models",None,None)
        time.sleep(.5)
        capture("native-catalog")
        paste("fixture-next")
        key("Return")
        key("Return")
        focus("Новая модель")
        key("ctrl+Return")
        focus("Настройки")
        key("alt+Up")
        key("alt+2")
        key("ctrl+n")
        focus("Новый промпт")
        paste("Технический перевод")
        key("Tab")
        paste("Единицы СИ сохраняй. Переведи на {language}")
        key("ctrl+Return")
        focus("Настройки")
        key("alt+3")
        key("ctrl+n")
        focus("Новый язык")
        paste("Беларуская")
        key("Return")
        focus("Настройки")
        key("alt+Up")
        capture("native-language")
        key("alt+4")
        capture("native-behavior")
        key("ctrl+s")
        focus("Translator Rust")
        data = get()
        assert data["models"]["current"]["model_name"] == "fixture-next", data["models"]
        assert data["models"]["available"][0]["model_name"] == "fixture-next"
        assert data["languages"]["current"] == data["languages"]["available"][1] == "Беларуская", data["languages"]
        assert data["prompts"]["current"]["text"] == "Единицы СИ сохраняй. Переведи на {language}", data["prompts"]
        assert data["font"] == {"family":"Arial","size":12}
        paste("Check the pressure.")
        key("ctrl+Return")
        wait(lambda:len(events)==before+2,"translated with changed model")
        doc = events[-1][1]
        assert doc["model"] == "fixture-next" and "Единицы СИ сохраняй. Переведи на Беларуская" in doc["messages"][0]["content"]
        time.sleep(.58)
        copy_result(expected)
        key("ctrl+comma")
        focus("Настройки")
        key("alt+5")
        capture("native-profile")
        export = td/"exported.json"
        key("ctrl+l")
        paste(str(export))
        key("ctrl+e")
        wait(lambda:export.exists(),"JSON export")
        assert json.loads(export.read_text())["models"] == data["models"]
        assert secret not in export.read_text()
        other = td/"alternate.json"
        alt = json.loads(export.read_text())
        alt["theme"]["mode"] = "light"
        alt["font"]["size"] = 17
        alt["languages"]["current"] = "English"
        other.write_text(json.dumps(alt,ensure_ascii=False))
        key("ctrl+l")
        paste(str(other))
        parent = active()
        key("ctrl+i")
        wait(lambda:active()!=parent, "import confirmation")
        assert get()["languages"]["current"] == "Беларуская"
        confirm_right()
        focus("Translator Rust")
        assert get()["languages"]["current"] == "English"
        assert get()["font"]["size"] == 17
        key("ctrl+plus")
        wait(lambda:get()["font"]["size"] == 18, "larger font persisted")
        key("ctrl+minus")
        wait(lambda:get()["font"]["size"] == 17, "smaller font persisted")
        key("ctrl+comma")
        focus("Настройки")
        key("alt+3")
        key("ctrl+f")
        paste("Беларуская")
        key("Return")
        key("ctrl+e")
        focus("Изменить язык")
        paste("Беларуская мова")
        key("Return")
        focus("Настройки")
        key("ctrl+s")
        focus("Translator Rust")
        assert get()["languages"]["available"] == ["Русский","Беларуская мова","English"]
        key("ctrl+comma")
        focus("Настройки")
        key("alt+3")
        parent = active()
        key("ctrl+Delete")
        wait(lambda:active()!=parent, "remove confirmation")
        confirm_right()
        focus("Настройки")
        key("ctrl+s")
        focus("Translator Rust")
        assert get()["languages"]["available"] == ["Русский","English"]
        key("ctrl+q")
        assert p.wait(timeout=4) == 0
        print("PASS provider catalog, search, new model/prompt, language CRUD, reorder, import, export, zoom and changed model translation",flush=True)
    except Exception:
        capture("settings-failure")
        print("last window",run("xdotool","getactivewindow","getwindowname"),flush=True)
        raise
    finally:
        stop(p)

def test_credential(td, endpoint):
    profile = td/"settings.json"
    config(profile, endpoint, False)
    p, win, env = launch(td)
    try:
        count = len(events)
        key("ctrl+comma")
        focus("Настройки")
        key("ctrl+e")
        focus("Изменить модель")
        key("ctrl+l")
        paste(secret)
        capture("native-masked")
        key("ctrl+Return")
        focus("Настройки")
        assert not (td/".env").exists()
        key("ctrl+s")
        focus("Translator Rust")
        assert secret not in profile.read_text()
        assert secret in (td/".env").read_text()
        assert (td/".env").stat().st_mode & 0o077 == 0
        paste("Manual")
        key("ctrl+Return")
        wait(lambda: active() != win, "custom endpoint prompt")
        capture("native-consent")
        assert len(events)==count
        key("Escape")
        focus("Translator Rust")
        time.sleep(.3)
        assert len(events)==count, "cancelling consent sent a request"
        key("ctrl+Return")
        wait(lambda: active() != win, "second custom endpoint prompt")
        confirm_right()
        focus("Translator Rust")
        wait(lambda: len(events)==count+1, "approved loopback request")
        assert events[-1][2] == "Bearer " + secret
        key("ctrl+comma")
        focus("Настройки")
        key("ctrl+e")
        model_window = focus("Изменить модель")
        key("ctrl+l")
        paste("discard-this-fixture")
        key("ctrl+Return")
        wait(lambda: active()!=model_window, "replace key confirmation")
        key("Escape")
        focus("Изменить модель")
        key("Escape")
        wait(lambda: active()!=model_window,"discard confirmation")
        confirm_right()
        focus("Настройки")
        key("alt+5")
        key("ctrl+l")
        clean = td/"public-export.json"
        paste(str(clean))
        key("ctrl+e")
        wait(clean.exists,"export after test key entry")
        assert secret not in clean.read_text()
        assert "discard-this-fixture" not in (td/".env").read_text()
        key("Escape")
        focus("Translator Rust")
        key("ctrl+q")
        assert p.wait(timeout=4)==0
        print("PASS masked credential, transactional save, 0600 .env, consent denial, approval, cancelled key replacement and secret-free export",flush=True)
    except Exception:
        capture("auth-failure")
        print("last window",run("xdotool","getactivewindow","getwindowname"),flush=True)
        raise
    finally:
        stop(p)

if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="translator-gtk-") as temp:
        td = pathlib.Path(temp)
        server = http.server.ThreadingHTTPServer(("127.0.0.1",0),Fixture)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        endpoint = f"http://127.0.0.1:{server.server_port}/v1"
        try:
            if not os.getenv("ONLY_SETTINGS"):
                test_demo(td)
                test_network(td, endpoint, False)
                test_network(td, endpoint, True)
            if not os.getenv("ONLY_AUTH"):
                test_settings(td, endpoint)
            test_credential(td, endpoint)
            trace = (proof/"gtk-events.log").read_text()
            assert not any(word in trace for word in [secret, sample, "Gtk-CRITICAL", "panicked at"])
            print("PASS no text/credentials in debug output",flush=True)
        finally:
            server.shutdown()

