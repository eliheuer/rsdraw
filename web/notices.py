"""Collect notices and exact source locations from the artifacts Cargo built for the browser."""
from collections import defaultdict
from html import escape
import gzip
import json
from pathlib import Path
import re
import shutil
import subprocess
import tomllib

WEB = Path(__file__).resolve().parent
ROOT = WEB.parent
SUPPLEMENTS = WEB / "license-supplements"
REPOSITORY = "https://github.com/eliheuer/rsdraw"

# Some crates omit the license files at the root of their upstream workspace.
# Bind each supplement to its published crate's .cargo_vcs_info.json revision.
IMAGING = ("imaging", "eea0e47503fdab1c4159a939797ba74acab19876")
SUPPLEMENT = {
    "imaging": IMAGING,
    "imaging_wgpu": IMAGING,
    "imaging_vello_cpu": IMAGING,
    "imaging_vello_hybrid": IMAGING,
    "profiling": ("profiling", "8271551172eb6fa4cba47369aedd93790c623df9"),
    "harfrust": ("harfrust", "efdae3142ab76a2f1524d72cff9e3dfdc5afd7ca"),
    "hexf-parse": ("hexf-parse", "4225763d744183d720f575ae96d04161b4d08ea0"),
}


def notice_files(root, package):
    paths = [path for path in root.rglob("*") if path.is_file() and
             path.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "COPYRIGHT", "NOTICE", "PATENTS", "AUTHORS"))]
    if package.get("license-file"):
        paths.append(root / package["license-file"])
    if paths:
        return paths
    name = package["name"]
    if name in SUPPLEMENT:
        folder, revision = SUPPLEMENT[name]
        if json.loads((root / ".cargo_vcs_info.json").read_text())["git"]["sha1"] == revision:
            paths = sorted((SUPPLEMENTS / folder).iterdir())
            if paths:
                return paths
    raise SystemExit(f"Review missing license texts for {name} {package['version']}")


# Embedded third-party code can carry its own terms, e.g. SunPro math inside libm.
COMMENT = re.compile(r"/\*.*?\*/|(?:^[ \t]*//[^\n]*(?:\n|$))+", re.MULTILINE | re.DOTALL)
NOTICE = re.compile(r"copyright|SPDX-License-Identifier|permission to use, copy|redistribution and use", re.I)


def source_notices(root):
    for path in (root / "src").rglob("*"):
        if path.suffix not in {".rs", ".wgsl", ".c", ".h", ".cpp"} or not path.is_file():
            continue
        contents = path.read_text()
        if NOTICE.search(contents):
            for match in COMMENT.finditer(contents):
                if NOTICE.search(match[0]):
                    yield path.relative_to(root), match[0].strip()


def write_notices(directory, messages, target, lock):
    directory.mkdir()
    manifests = {}
    for line in messages.splitlines():
        artifact = json.loads(line)
        if artifact["reason"] != "compiler-artifact":
            continue
        manifest = Path(artifact["manifest_path"])
        if manifest.is_relative_to(ROOT / "crates"):
            continue
        if not artifact["package_id"].startswith("registry+https://github.com/rust-lang/crates.io-index#"):
            raise SystemExit(f"Review source distribution for {artifact['package_id']}")
        compiled = any(Path(f).is_relative_to(target) and f.endswith(".rlib") for f in artifact["filenames"])
        manifests[manifest] = manifests.get(manifest, False) or compiled

    checksums = {(p["name"], p["version"]): p["checksum"] for p in lock["package"] if "checksum" in p}
    excerpts = defaultdict(list)
    packages = []
    for manifest, runtime in manifests.items():
        package = tomllib.loads(manifest.read_text())["package"]
        name, version = package["name"], package["version"]
        source = f"https://static.crates.io/crates/{name}/{name}-{version}.crate"
        packages.append((name, version, runtime, package.get("license", ""), source, checksums[name, version]))
        if runtime:
            for path in notice_files(manifest.parent, package):
                excerpts[path.read_text()].append(f"{name} {version} ({path.name})")
            for path, content in source_notices(manifest.parent):
                excerpts[content].append(f"{name} {version} ({path})")

    lines = ["Rust packages compiled for the WebAssembly target", ""]
    rows = []
    for name, version, runtime, license_id, source, checksum in sorted(packages):
        if runtime:
            lines.append(f"{name} {version}    {license_id}")
        role = "WASM" if runtime else "build tool"
        rows.append(f'<li><a href="{escape(source)}">{escape(name)} {escape(version)}</a> ({role}) '
                    f'<small>SHA-256 <code>{checksum}</code></small></li>')
    for content, owners in sorted(excerpts.items(), key=lambda pair: sorted(pair[1])):
        lines.extend(["", "=" * 72, *sorted(set(owners)), "", content])
    (directory / "dependencies.txt").write_text("\n".join(lines))

    sysroot = subprocess.check_output(["rustc", "--print", "sysroot"], cwd=ROOT, text=True).strip()
    runtime_notice = Path(sysroot) / "share/doc/rust/COPYRIGHT-library.html"
    rustc = subprocess.check_output(["rustc", "-vV"], cwd=ROOT, text=True)
    rust_revision = next(line.split()[1] for line in rustc.splitlines() if line.startswith("commit-hash:"))
    if runtime_notice.exists():
        shutil.copyfile(runtime_notice, directory / "rust-standard-library.html")
    else:
        # Minimal Rust installations omit rust-docs. Use the notices for this exact toolchain.
        cached_notice = SUPPLEMENTS / "rust" / f"{rust_revision}.html.gz"
        if not cached_notice.exists():
            raise SystemExit("Install notices for the active Rust toolchain with rustup component add rust-docs")
        (directory / "rust-standard-library.html").write_bytes(gzip.decompress(cached_notice.read_bytes()))
    shutil.copyfile(ROOT / "LICENSE", directory / "LICENSE")
    shutil.copyfile(SUPPLEMENTS / "perfect-freehand/LICENSE", directory / "perfect-freehand-MIT.txt")
    font_links = []
    for path in sorted((ROOT / "assets/fonts").glob("*OFL.txt")):
        shutil.copyfile(path, directory / path.name)
        font_links.append(f'<li><a href="{escape(path.name)}">{escape(path.name)}</a></li>')

    # A local preview may be dirty or built from a source archive without .git.
    rev = subprocess.run(["git", "rev-parse", "--verify", "HEAD"], cwd=ROOT, capture_output=True, text=True)
    status = subprocess.run(["git", "status", "--porcelain", "--", "Cargo.*", "rust-toolchain.toml",
                             "crates", "assets", "web", "LICENSE", "README.md"], cwd=ROOT, capture_output=True, text=True)
    revision = rev.stdout.strip()
    if rev.returncode == status.returncode == 0 and not status.stdout:
        source_link = f'<a href="{REPOSITORY}/archive/{revision}.tar.gz">Download rsdraw source for this build</a> ({revision}).'
    else:
        source_link = f'Local preview. <a href="{REPOSITORY}">Browse the upstream rsdraw repository</a>.'
    (directory / "index.html").write_text(f"""<!doctype html>
<html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<title>rsdraw source and licenses</title>
<style>body{{max-width:60rem;margin:2rem auto;padding:0 1rem;font:1rem/1.5 system-ui}}code{{overflow-wrap:anywhere}}</style>
<h1>rsdraw source and licenses</h1>
<p>Copyright © Eli Heuer and contributors. You may share and modify rsdraw under the
<a href="LICENSE">GNU General Public License, version 3 or later</a>. It comes without warranty.</p>
<p>{source_link} The README contains build instructions. Cargo.lock pins the dependencies.</p>
<h2>Credits and license texts</h2>
<ul><li><a href="perfect-freehand-MIT.txt">perfect-freehand · Stephen Ruiz Ltd · MIT</a></li>
<li><a href="dependencies.txt">Rust crate notices and license texts</a></li>
<li><a href="rust-standard-library.html">Rust standard library notices</a> · <a href="https://github.com/rust-lang/rust/tree/{rust_revision}/library">Library source</a></li>
{''.join(font_links)}</ul>
<h2>Dependency source archives</h2>
<p>These exact package sources were used to build the WebAssembly library and its build tools.</p>
<ul>{''.join(rows)}</ul></html>""")
