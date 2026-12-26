"""Package the Worker bindings and stage through the common CoreKit verifier."""

import argparse
from pathlib import Path
import subprocess
import sys
from zipfile import ZipFile
import tempfile

repo = Path(__file__).resolve().parents[1]
parser = argparse.ArgumentParser(description=__doc__)
for name in ("manager", "corekit", "pkg", "output"):
    parser.add_argument(name, type=Path)
parser.add_argument("--target", required=True, choices=["wasm32-unknown-unknown"])
args = parser.parse_args()
manager = args.manager.resolve() / "Platforms/Web"
sys.path.insert(0, str(manager))
sys.path.insert(0, str(args.corekit.resolve() / "tools/core-ci"))
from web import package_core
from stage_web import stage

out = args.output.resolve()
out.mkdir(parents=True, exist_ok=True)
descriptor = repo / "crates/shinki-emu-siglus-web/web.json"
package_core(repo, descriptor, args.pkg, out, "http://127.0.0.1")
commit = subprocess.check_output(
    ["git", "rev-parse", "HEAD"], cwd=repo, text=True
).strip()
stage(
    repo,
    "https://github.com/Project-Shinkirou/siglus_rs",
    commit,
    "siglus_rs",
    args.target,
    out / "v2/siglus_rs-web.zip",
    out / "staged",
    attribution=Path(".shinki/release-attribution.json"),
)
(archive,) = (out / "staged").glob("*.zip")
with tempfile.TemporaryDirectory() as tmp, ZipFile(archive) as z:
    root = Path(tmp)
    (root / "bindings.mjs").write_bytes(z.read("bindings.js"))
    (root / "core-loader.mjs").write_bytes((manager / "core-loader.js").read_bytes())
    (root / "core.wasm").write_bytes(z.read("shinki_emu_core.wasm"))
    subprocess.run(
        [
            "node",
            "--input-type=module",
            "-e",
            """
import {readFileSync} from 'node:fs'
import init, {CoreKitSession} from './bindings.mjs'
import {checkedQuery} from './core-loader.mjs'
import assert from 'node:assert/strict'
const api = await init({module_or_path:readFileSync('core.wasm')})
const query = checkedQuery(api)
assert.throws(() => new CoreKitSession(query, [['unknown',0]], 960, 540), /probe status/)
""",
        ],
        cwd=root,
        check=True,
    )
