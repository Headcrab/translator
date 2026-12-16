#!/usr/bin/env python3
"""Verify the shipped executable itself, on Windows or cross-build host.
Usage: python tools/check-pe.py <translator-rs.exe>
This is not a substitute for smoke-windows.ps1 on a real Windows desktop.
"""
import hashlib
from pathlib import Path
import re
import struct
import sys
from xml.etree import ElementTree as ET

here = Path(__file__).resolve().parents[1]
exe = Path(sys.argv[1]).read_bytes()
ico = (here / "../native-common/assets/icon.ico").read_bytes()
version = re.search(r'^version = "([^"]+)"', (here / 'Cargo.toml').read_text(), re.M)[1]
common_version = re.search(r'^version = "([^"]+)"', (here / '../native-common/Cargo.toml').read_text(), re.M)[1]
url = 'https://github.com/Headcrab/translator'
assert version == common_version, (version,common_version)
def u16(b, offset): return struct.unpack_from('<H', b, offset)[0]
def u32(b, offset): return struct.unpack_from('<I', b, offset)[0]
def u64(b, offset): return struct.unpack_from('<Q', b, offset)[0]

pe=u32(exe,60)
assert exe[:2] == b'MZ' and exe[pe:pe+4] == b'PE\0\0' and u16(exe,pe+4) == 0x8664
count=u16(exe,pe+6)
opt=pe+24
assert u16(exe,opt)==0x20b and u16(exe,opt+68)==2
assert u16(exe,opt+70)&0x160==0x160, 'ASLR / high-entropy VA / DEP'
sections=opt+u16(exe,pe+20)

def offset(va):
    for i in range(count):
        sec=sections+40*i
        begin, n, raw = struct.unpack_from('<III',exe,sec+12)
        if begin <= va < begin+n: return raw + va - begin
    raise ValueError(f'Invalid RVA {va:#x}')

def string_z(start):
    return exe[start:exe.index(0,start)].decode('ascii')

imports={}
pos=offset(u32(exe,opt+112+8))
while u32(exe,pos+12):
    lib=string_z(offset(u32(exe,pos+12))).lower()
    funcs=imports.setdefault(lib,set())
    table=offset(u32(exe,pos) or u32(exe,pos+16))
    pos+=20
    while u64(exe,table):
        entry=u64(exe,table)
        table+=8
        if entry>>63==0: funcs.add(string_z(offset(entry)+2))
for dll, symbols in {
    'user32.dll': 'CreateWindowExW RegisterHotKey IsDialogMessageW MessageBoxW CreateMenu CreatePopupMenu',
    'comdlg32.dll':'ChooseFontW GetOpenFileNameW GetSaveFileNameW',
    'comctl32.dll':'TaskDialogIndirect InitCommonControlsEx',
    'uxtheme.dll':'SetWindowTheme',
    'shell32.dll':'ShellExecuteW',
}.items():
    assert set(symbols.split()) <= imports[dll], dll
assert not any(re.match('(python|qt|libgcc|libstdc|libwinpthread|webview)',name) for name in imports), imports.keys()
print('PE32+ x64 GUI / DEP / high-entropy ASLR; native window, menus, dialogs, hotkey and browser APIs: PASS')
print('Imported DLLs:', ', '.join(sorted(imports)))

base=offset(u32(exe,opt+112+16))
resources={}
def walk(start,path):
    n=u16(exe,start+12)+u16(exe,start+14)
    for i in range(n):
        key,val=struct.unpack_from('<II',exe,start+16+8*i)
        if val>>31: walk(base+(val&0x7fffffff),path+(key,))
        else:
            data,size=struct.unpack_from('<II',exe,base+val)
            start_payload=offset(data)
            payload=exe[start_payload:start_payload+size]
            assert len(payload)==size
            resources[path+(key,)]=payload
walk(base,())

manifest=resources[(24,1,0)]
xml=ET.fromstring(manifest)
required={b'Microsoft.Windows.Common-Controls',b'6.0.0.0',b'asInvoker',b'PerMonitorV2',(version+'.0').encode()}
assert all(n in manifest for n in required)
print('Common Controls v6 / asInvoker / per-monitor DPI v2 manifest: PASS')

version_blob=resources[(16,1,1033)]
def parse_block(offset):
    end=offset+u16(version_blob,offset)
    n=u16(version_blob,offset+2)
    text=u16(version_blob,offset+4)
    z=offset+6
    while u16(version_blob,z):z+=2
    name=version_blob[offset+6:z].decode('utf-16-le')
    value=(z+2+3)&~3
    n*=1+text
    raw=version_blob[value:value+n]
    child=(value+n+3)&~3
    children={}
    while child<end:
        label,data,nested,child=parse_block(child)
        children[label]=(data,nested)
        child=(child+3)&~3
    return name,raw,children,end

name,fixed,sections,end=parse_block(0)
assert name=='VS_VERSION_INFO' and end==len(version_blob)
major,minor,patch=map(int,version.split('.'))
assert struct.unpack_from('<6I',fixed)==(0xfeef04bd,0x10000,(major<<16)|minor,patch<<16,(major<<16)|minor,patch<<16)
fields={k:v[0].decode('utf-16-le').rstrip('\0') for k,v in sections['StringFileInfo'][1]['040904B0'][1].items()}
assert fields['ProductVersion']==fields['FileVersion']==version
assert fields['ProductName']=='Translator Rust' and fields['Comments']==url
assert url.encode() in exe, 'runtime hyperlink is missing'
assert 'О программе'.encode() in exe, 'About command is missing'
assert 'Версия '.encode() in exe
print('Runtime About command, embedded project URL, Product/File version:',version,'PASS')
grp=resources[(14,1,1033)]
assert u16(ico,4)==u16(grp,4)==7
sizes=[]
for i in range(u16(grp,4)):
    a,b=6+16*i,6+14*i
    index=u16(grp,b+12)
    size,start=u32(ico,a+8),u32(ico,a+12)
    assert resources[(3,index,1033)]==ico[start:start+size]
    sizes.append(ico[a] or 256)
print('Embedded icons match source:',sizes, 'PASS')
print(hashlib.sha256(exe).hexdigest(),len(exe),'bytes')

