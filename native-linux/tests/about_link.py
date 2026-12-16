#!/usr/bin/env python3
"""Verify GTK's link actually hands the exact URL to a synthetic system browser.
No request to GitHub and no interaction with the user's default browser.
"""
import os
import pathlib
import subprocess as sp
import sys
import tempfile
import time

if os.environ.get("TRANSLATOR_ISOLATED_X11") != "1":
    sys.exit("Requires a disposable X11 desktop and TRANSLATOR_ISOLATED_X11=1")
binary = pathlib.Path(sys.argv[1]).resolve()
proof = pathlib.Path(sys.argv[2]).resolve()
proof.mkdir(parents=True, exist_ok=True)
with tempfile.TemporaryDirectory(prefix="gtk-url-") as work:
    base = pathlib.Path(work)
    env = {k:v for k,v in os.environ.items() if k in
           {"DISPLAY","XAUTHORITY","PATH","LANG","LC_ALL","LD_LIBRARY_PATH","XDG_RUNTIME_DIR"}}
    env.update(HOME=work, XDG_CONFIG_HOME=work, XDG_DATA_HOME=work,
        XDG_DATA_DIRS=str(base)+":/usr/share", XDG_CACHE_HOME=work,
        GTK_USE_PORTAL="0", GSETTINGS_BACKEND="memory", GTK_THEME="Adwaita", GDK_BACKEND="x11",
        NO_AT_BRIDGE="1", LC_ALL="C.UTF-8")
    def run(*args):
        return sp.run([str(a) for a in args],cwd=work,stdout=sp.PIPE,stderr=sp.PIPE,
                      env=env,timeout=6,check=True).stdout.decode().strip()
    browser = base/"qa-url-handler"
    browser.write_text("#!/bin/sh\nprintf '%s' \"$1\" > \""+str(base/"opened")+"\"\n")
    browser.chmod(0o700)
    (base/"applications").mkdir()
    (base/"applications"/"translator-test.desktop").write_text(
        "[Desktop Entry]\nName=Translator QA URL receiver\nType=Application\nNoDisplay=true\n"
        f"Exec={browser} %u\nMimeType=x-scheme-handler/https;\n")
    (base/"mimeapps.list").write_text(
        "[Default Applications]\nx-scheme-handler/https=translator-test.desktop;\n")
    result = run("gio","mime","x-scheme-handler/https")
    assert result and "translator-test.desktop" in result.splitlines()[0],result
    p = sp.Popen([binary,"--demo","--debug"],env=env,cwd=work)
    try:
        win = run("xdotool","search","--sync","--onlyvisible","--name","^Translator Rust").splitlines()[0]
        run("xdotool","windowactivate","--sync",win)
        time.sleep(.4)
        run("xdotool","mousemove","--window",win,"141","11","click","1")
        time.sleep(.2)
        run("xdotool","key","Down","Return")
        about = run("xdotool","search","--sync","--onlyvisible","--name","^О программе").splitlines()[0]
        time.sleep(.45)
        run("import","-window",about,proof/"native-about-menu.png")
        geo = {k:int(v) for k,v in (s.split("=") for s in run("xdotool","getwindowgeometry","--shell",about).splitlines())}
        run("xdotool","mousemove","--window",about,geo["WIDTH"]//2,geo["HEIGHT"]-83,"click","1")
        for _ in range(40):
            if (base/"opened").exists():break
            time.sleep(.06)
        assert (base/"opened").read_text()=="https://github.com/Headcrab/translator"
        print("PASS Help menu → GTK About → click → exact URL received by isolated Gio HTTPS handler")
        run("xdotool","key","Escape")
        time.sleep(.25)
        run("xdotool","key","ctrl+q")
        assert p.wait(timeout=3)==0
    finally:
        if p.poll() is None:
            p.terminate()
            p.wait(timeout=5)

