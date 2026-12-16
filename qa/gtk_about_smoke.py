#!/usr/bin/env python3
import json, os, pathlib, subprocess as sp, sys, tempfile, time

exe=pathlib.Path(sys.argv[1]).resolve()
out=pathlib.Path(sys.argv[2]).resolve()
out.mkdir(parents=True,exist_ok=True)

def run(*args):
    return sp.check_output(args,stderr=sp.DEVNULL,timeout=8).decode("utf-8")

def await_value(f, timeout=8.0):
    deadline=time.monotonic()+timeout
    while time.monotonic()<deadline:
        try:
            v=f()
            if v:
                return v
        except (sp.CalledProcessError,sp.TimeoutExpired):
            pass
        time.sleep(.10)
    raise AssertionError(f"Not observed: {f}")

def window(name):
    result=run("xdotool","search","--onlyvisible","--name",name).splitlines()
    return result[-1] if result else None

def screen(w,name):
    sp.run(["import","-window",w,str(out/name)],check=True,timeout=9)

with tempfile.TemporaryDirectory(prefix="native-review-") as td:
    log=out/"gtk-about-smoke.log"
    env=os.environ.copy()
    env.update(HOME=td,XDG_CONFIG_HOME=td,XDG_CACHE_HOME=td,XDG_DATA_HOME=td)
    env.pop("LLM_TRANSLATOR_SETTINGS_FILE", None)
    sandbox=pathlib.Path(td)
    (sandbox/"applications").mkdir()
    mark=sandbox/"clicked-uri.txt"
    grab=sandbox/"capture-uri"
    grab.write_text(f"#!/bin/sh\nprintf '%s' \"$1\" > '{mark}'\n")
    grab.chmod(0o700)
    (sandbox/"applications"/"native-qa-browser.desktop").write_text(
        f"[Desktop Entry]\nType=Application\nName=Native QA Browser\nExec={grab} %u\n"
        "NoDisplay=true\nTerminal=false\nMimeType=x-scheme-handler/https;\n")
    (sandbox/"mimeapps.list").write_text(
        "[Default Applications]\nx-scheme-handler/https=native-qa-browser.desktop\n")
    default_handler=sp.check_output(["gio","mime","x-scheme-handler/https"],env=env).decode()
    assert default_handler.splitlines()[0].strip().endswith("native-qa-browser.desktop"), default_handler
    with log.open("wb") as fd:
        proc=sp.Popen([str(exe),"--demo","--debug"],env=env,stdout=fd,stderr=fd)
        try:
            win=await_value(lambda:window("^Translator Rust"))
            run("xdotool","windowactivate","--sync",win)
            run("xdotool","key","ctrl+Return")
            time.sleep(.85)
            screen(win,"Translator-Rust-0.2.0-GTK.png")
            run("xdotool","key","F1")
            about=await_value(lambda:window("^О программе"))
            expected="[GTK AboutDialog] 0.2.0 https://github.com/Headcrab/translator"
            await_value(lambda:expected in log.read_text(errors="replace"))
            def painted():
                name="Translator-Rust-0.2.0-About.png"
                screen(about,name)
                return (out/name).stat().st_size>1000
            await_value(painted)
            # All HTTPS navigation in this isolated process is intercepted
            # by the QA handler; no browser or external network is used.
            run("xdotool","mousemove","--window",about,"210","183","click","1")
            await_value(lambda:mark.exists() and mark.read_text()=="https://github.com/Headcrab/translator")
            run("xdotool","key","Escape")
            run("xdotool","windowactivate","--sync",win)
            run("xdotool","key","ctrl+shift+y")
            result="Новая панель управления готова к испытаниям. Прежде чем перезапускать насос, убедитесь, что аварийный сигнал квитирован."
            await_value(lambda: run("xclip","-selection","clipboard","-target","UTF8_STRING","-o") == result)
            assert not list(pathlib.Path(td).rglob("settings.json")), "demo created a settings profile"
            print(json.dumps({"gtk_native_dialog": True, "version": "0.2.0",
                              "website":"https://github.com/Headcrab/translator", "link_dispatched":True,
                              "demo_translation_and_clipboard": True, "demo_settings_written":False}, ensure_ascii=False))
        finally:
            proc.terminate()
            try: proc.wait(timeout=4)
            except sp.TimeoutExpired:
                proc.kill()
                proc.wait()
