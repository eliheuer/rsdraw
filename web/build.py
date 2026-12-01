"""Build a relocatable rsdraw site in target/web or the specified directory."""
import argparse
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import tomllib

from notices import write_notices

ROOT = Path(__file__).resolve().parents[1]
WEB = ROOT / "web"


def run(*args, **kwargs):
    return subprocess.run(args, cwd=ROOT, check=True, **kwargs)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out-dir", type=Path, default=ROOT / "target/web")
    parser.add_argument("--keep-names", action="store_true", help="Retain WASM symbol names for debugging and profiling")
    args = parser.parse_args()
    dest = args.out_dir.resolve()
    lock = tomllib.loads((ROOT / "Cargo.lock").read_text())
    version = next(p["version"] for p in lock["package"] if p["name"] == "wasm-bindgen")
    tool = os.environ.get("WASM_BINDGEN", "wasm-bindgen")
    if run(tool, "--version", capture_output=True, text=True).stdout.strip() != f"wasm-bindgen {version}":
        raise SystemExit(f"Install the matching CLI: cargo install wasm-bindgen-cli --version {version} --locked")
    target = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target")).resolve()
    env = os.environ.copy()
    env["CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUSTFLAGS"] = (
        env.get("CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUSTFLAGS", "") + " -C target-feature=+simd128"
    ).strip()
    build = run("cargo", "build", "--locked", "--release", "--target", "wasm32-unknown-unknown",
                "-p", "rsdraw_web", "--message-format=json-render-diagnostics",
                env=env, stdout=subprocess.PIPE, text=True)
    dest.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as tmp:
        assets = Path(tmp) / "assets"
        assets.mkdir()
        bindgen_args = ["--target", "web", "--no-typescript", "--out-dir", str(assets / "pkg")]
        if not args.keep_names:
            bindgen_args.append("--remove-name-section")
        run(tool, str(target / "wasm32-unknown-unknown/release/rsdraw_web.wasm"), *bindgen_args)
        for name in ("app.js", "display.js", "style.css"):
            shutil.copyfile(WEB / name, assets / name)
        write_notices(assets / "licenses", build.stdout, target / "wasm32-unknown-unknown", lock)
        digest = hashlib.sha256()
        for path in sorted(assets.rglob("*")):
            if path.is_file():
                digest.update(path.relative_to(assets).as_posix().encode() + b"\0")
                digest.update(hashlib.sha256(path.read_bytes()).digest())
        name = "assets-" + digest.hexdigest()[:16]
        shutil.copytree(assets, dest / name, dirs_exist_ok=True)
        (dest / "index.html").write_text((WEB / "index.html").read_text().replace("ASSET_DIR", name))
        print(dest / "index.html")


if __name__ == "__main__":
    main()
