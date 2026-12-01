# SPDX-License-Identifier: GPL-3.0-only
# SPDX-FileCopyrightText: 2026 Noctyros
"""Build static eframe/WASM assets without Node, Trunk or a server runtime."""
import argparse,hashlib,os,shutil,subprocess,tarfile,tempfile,tomllib,urllib.request
from pathlib import Path
ROOT=Path(__file__).resolve().parents[2]
VERSION="0.2.130"
CLI_SHA="844d23f1b56097549b936dd2e0d561fadebc1e8c9e985d5068b6b919654104ad"
def run(*args,**kwargs):
    subprocess.run(args,check=True,cwd=ROOT,**kwargs)
def build(output,bindgen,install=False,offline=False):
    output=output.resolve()
    if output.exists() and any(output.iterdir()):
        raise ValueError("Web output must be a new or empty directory")
    if output==ROOT or ROOT in output.parents and "target" not in output.parts and "dist" not in output.parts:
        raise ValueError("Web output must be an ignored target/dist directory or outside source")
    if not bindgen and install:
        if os.name!="nt":raise ValueError("Use cargo install wasm-bindgen-cli --version 0.2.130 --locked on this host")
        cache=Path(os.environ.get("CARGO_TARGET_DIR",ROOT/"app/target"))/"web-tools"
        cache.mkdir(parents=True,exist_ok=True)
        name=f"wasm-bindgen-{VERSION}-x86_64-pc-windows-msvc.tar.gz"
        archive=cache/name
        if not archive.exists():
            with urllib.request.urlopen(f"https://github.com/wasm-bindgen/wasm-bindgen/releases/download/{VERSION}/{name}") as r:
                data=r.read()
            if hashlib.sha256(data).hexdigest()!=CLI_SHA:raise ValueError("Web build tool checksum mismatch")
            archive.write_bytes(data)
        if hashlib.sha256(archive.read_bytes()).hexdigest()!=CLI_SHA:raise ValueError("Cached tool checksum mismatch")
        with tarfile.open(archive) as t:t.extractall(cache,filter="data")
        bindgen=str(cache/name.removesuffix(".tar.gz")/"wasm-bindgen.exe")
    bindgen=bindgen or shutil.which("wasm-bindgen")
    if not bindgen:raise ValueError("Install wasm-bindgen-cli 0.2.130 or use --install-tool (Windows)")
    if subprocess.check_output([bindgen,"--version"],text=True).strip()!=f"wasm-bindgen {VERSION}":
        raise ValueError("wasm-bindgen CLI must match the locked Rust dependency")
    env=os.environ.copy();env.pop("RUSTFLAGS",None)
    env["CARGO_ENCODED_RUSTFLAGS"]="\x1f".join([f"--remap-path-prefix={ROOT}=/retrohatch",f"--remap-path-prefix={Path.home()/'.cargo'}=/cargo"])
    command=["cargo","build","--release","--locked","--lib","--target","wasm32-unknown-unknown","--manifest-path","app/Cargo.toml"]
    if offline:command.append("--offline")
    run(*command,env=env)
    target=Path(os.environ.get("CARGO_TARGET_DIR",ROOT/"app/target"))
    wasm=target/"wasm32-unknown-unknown/release/retrohatch.wasm"
    output.mkdir(parents=True,exist_ok=True)
    run(bindgen,str(wasm),"--target","web","--out-dir",str(output/"pkg"),"--out-name","retrohatch","--no-typescript")
    shutil.copyfile(ROOT/"app/web/index.html",output/"index.html")
    for name in ("LICENSE","COPYRIGHT.md","THIRD_PARTY_NOTICES.md","THIRD_PARTY_LICENSES.md"):
        shutil.copyfile(ROOT/name,output/name)
    shutil.copytree(ROOT/"LICENSES",output/"LICENSES")
    shutil.copytree(ROOT/"app/LICENSES",output/"app/LICENSES")
    version=tomllib.loads((ROOT/"app/Cargo.toml").read_text(encoding="utf-8"))["package"]["version"]
    (output/"SOURCE.md").write_text(f"RetroHatch {version} browser build. Matching GPL source, vendored dependencies and build instructions: https://github.com/noctyros-de/RetroHatch/releases/tag/v{version}. No firmware is included. See DEPLOYMENT.md.\n",encoding="utf-8")
    shutil.copyfile(ROOT/"developer/WEB.md",output/"DEPLOYMENT.md")
    print("Static browser build:",output)
if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--output",type=Path,required=True);p.add_argument("--bindgen",default=os.environ.get("WASM_BINDGEN"))
    p.add_argument("--install-tool",action="store_true");p.add_argument("--offline",action="store_true")
    a=p.parse_args();build(a.output,a.bindgen,a.install_tool,a.offline)
