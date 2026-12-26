"""Exercise the packaged core with Manager Worker and an explicit clocked null sink."""

from pathlib import Path
import argparse, hashlib, json, sys, tempfile, shutil, threading
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from zipfile import ZipFile
from playwright.sync_api import sync_playwright

parser = argparse.ArgumentParser()
for item in ("manager", "pkg", "game", "output"):
    parser.add_argument(item, type=Path)
parser.add_argument("--archive", type=Path)
parser.add_argument("--audio-device", choices=["nullaudiodevice"], required=True)
args = parser.parse_args()
web = args.manager.resolve() / "Platforms/Web"
sys.path.insert(0, str(web))
from web import package_core

repo = Path(__file__).resolve().parents[2]
output = args.output.resolve()
output.mkdir(parents=True, exist_ok=True)
if not args.archive:
    package_core(
        repo, Path(__file__).with_name("web.json"), args.pkg, output, "http://localhost"
    )
files = sorted(
    p.resolve()
    for p in args.game.rglob("*")
    if p.is_file()
    and p.suffix.lower()
    in (
        ".pck",
        ".dat",
        ".toml",
        ".gan",
        ".ini",
        ".g00",
        ".nwa",
        ".ogg",
        ".wav",
        ".omv",
        ".g01",
        ".ovk",
        ".owp",
        ".tcr",
        ".png",
        ".otf",
        ".bmp",
        ".wmv",
    )
    and not p.relative_to(args.game).parts[0].lower() == "savedata"
)
assert files and all(p.is_relative_to(args.game.resolve()) for p in files)
with tempfile.TemporaryDirectory() as temp:
    folder = Path(temp)
    with ZipFile(args.archive or output / "v2/siglus_rs-web.zip") as archive:
        for f in json.loads(archive.read("core.json"))["files"]:
            assert hashlib.sha256(archive.read(f["path"])).hexdigest() == f["sha256"]
        for name in ("shinki_emu_core.wasm", "bindings.js", "adapter.js"):
            (folder / name).write_bytes(archive.read(name))
    for name in ("worker.js", "gpu.js", "core-loader.js"):
        shutil.copyfile(web / name, folder / name)
    (folder / "index.html").write_text(
        '<input type="file" multiple><canvas width="960" height="540"></canvas>'
    )
    server = ThreadingHTTPServer(
        ("127.0.0.1", 0), partial(SimpleHTTPRequestHandler, directory=temp)
    )
    threading.Thread(target=server.serve_forever, daemon=True).start()
    try:
        with sync_playwright() as pw:
            browser = pw.chromium.launch(
                channel="chrome",
                args=["--disable-audio-output", "--enable-unsafe-swiftshader"],
            )
            page = browser.new_page()
            page.on("console", lambda msg: print(msg.text, flush=True))
            page.on("pageerror", lambda msg: print(msg, flush=True))
            page.goto("http://127.0.0.1:%d/" % server.server_port)
            page.locator("input").set_input_files([str(p) for p in files])
            page.evaluate(
                """async (paths) => {
              const fetchBytes = async path => (await fetch(path)).arrayBuffer()
              const files = [...document.querySelector('input').files]
              const canvas = document.querySelector('canvas').transferControlToOffscreen()
              const w = new Worker('./worker.js', {type:'module'})
              const {port1,port2} = new MessageChannel()
              window.evidence = {reports:0, pcm:0, nonzero:false}
              window.worker = w
              let sink, pending = 0
              port1.onmessage = ({data}) => {
                pending--
                if (!(data instanceof Float32Array) || data.length!==1920)
                  evidence.error='bad stereo PCM'
                evidence.pcm += data.length/2
                if (data.some(x=>x!==0)) evidence.nonzero = true
              }
              w.onerror = e => evidence.error=e.message
              w.onmessage = ({data}) => {
                const {type}=data
                if(type==='started') sink=setInterval(()=>{
                  if (pending<8) {pending++;port1.postMessage(960)}
                },20)
                if(type==='performance') {
                  evidence.reports++
                  if(evidence.reports===2) w.postMessage({type:'snapshot'})
                  if(evidence.reports>=12 && evidence.reports%3===0) {
                    for (const kind of [4,5])
                      w.postMessage({type:'input',kind,code:13,x:0,y:0,value:0})
                  }
                }
                if(type==='surface') evidence.snapshot=data.size
                if(type==='error') evidence.error=data.message
                if(type==='closed'||type==='error') {clearInterval(sink);evidence.done=true}
              }
              w.postMessage({type:'start',files,paths,saves:[],
                canvas,width:960,height:540, sampleRate:48000,audioPort:port2,
                display:{passes:[],period:0},glue:await fetchBytes('bindings.js'),
                wasm:await fetchBytes('shinki_emu_core.wasm'),adapter:await fetchBytes('adapter.js')
              },[canvas,port2])
            }""",
                [p.relative_to(args.game.resolve()).as_posix() for p in files],
            )
            page.wait_for_function(
                "evidence.error || evidence.done || (evidence.reports>=5 && evidence.snapshot && evidence.pcm)",
                timeout=90000,
            )
            result = page.evaluate("evidence")
            print(result, flush=True)
            assert (
                not result.get("error") and result.get("snapshot") == 960 * 540 * 4
            ), result
            page.locator("canvas").screenshot(path=output / "frame.png")
            page.evaluate("""() => {
              for (const kind of [4,5]) worker.postMessage({type:'input',kind,code:13,x:0,y:0,value:0})
              worker.postMessage({type:'pause',mask:1})
              worker.postMessage({type:'pause',mask:0})
            }""")
            page.wait_for_function(
                "evidence.done || (evidence.reports>=12 && evidence.nonzero) || evidence.reports>=35",
                timeout=65000,
            )
            page.locator("canvas").screenshot(path=output / "after-input.png")
            page.evaluate("worker.postMessage({type:'close'})")
            page.wait_for_function("evidence.done", timeout=15000)
            result = page.evaluate("evidence")
            print(result)
            assert (
                not result.get("error") and result["reports"] >= 7 and result["nonzero"]
            )
            browser.close()
    finally:
        server.shutdown()
        server.server_close()
