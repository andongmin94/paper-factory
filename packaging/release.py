"""Build the release folder and ZIP for this computer, with every notice it must carry.

Run from anywhere: python packaging/release.py
"""

import hashlib
import json
import os
import platform
import re
import shutil
import subprocess
import sys
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
NOTICE = re.compile(r"(licen[cs]e|copying|notice|copyright|unlicense|ofl)", re.IGNORECASE)
CODE = {".rs", ".py", ".toml", ".json", ".sh"}


def output(*command):
    return subprocess.run(
        command, cwd=ROOT, check=True, stdout=subprocess.PIPE, encoding="utf-8"
    ).stdout


def packages(target):
    """The normal dependencies compiled into the app for `target`."""
    metadata = json.loads(
        output("cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", target)
    )
    nodes = {node["id"]: node for node in metadata["resolve"]["nodes"]}
    root = metadata["resolve"]["root"]
    seen, pending = set(), [root]
    while pending:
        current = pending.pop()
        if current in seen:
            continue
        seen.add(current)
        for dep in nodes[current]["deps"]:
            if any(kind["kind"] is None for kind in dep["dep_kinds"]):
                pending.append(dep["pkg"])
    found = {package["id"]: package for package in metadata["packages"]}
    app = found[root]
    return app, sorted(
        (found[id] for id in seen if id != root), key=lambda p: (p["name"], p["version"])
    )


def notice_files(folder):
    skip = {"target", ".git", "tests", "node_modules"}
    return sorted(
        path
        for path in folder.rglob("*")
        if path.is_file()
        and NOTICE.search(path.name)
        and path.suffix.lower() not in CODE
        and not skip.intersection(path.relative_to(folder).parts)
    )


def notices(dependencies):
    """One text with each package's terms; identical license texts appear once.

    Some packages are published without their license text. Those offering Apache-2.0 use its
    standard text; the others need a copy from their repository in packaging/licenses.
    """
    apache = (ROOT / "src/ui/LICENSE-APACHE").read_text(encoding="utf-8").strip()
    texts, index, missing = {}, [], []
    for package in dependencies:
        numbers = []
        files = notice_files(Path(package["manifest_path"]).parent)
        copy = ROOT / f"packaging/licenses/{package['name']}.txt"
        if not files and copy.is_file():
            files = [copy]
        elif not files and "Apache-2.0" in (package["license"] or ""):
            numbers.append(texts.setdefault(apache, len(texts) + 1))
        for path in files:
            text = path.read_text(encoding="utf-8", errors="replace").strip()
            if text:
                numbers.append(texts.setdefault(text, len(texts) + 1))
        name = f"{package['name']} {package['version']}"
        terms = package["license"] or "see text"
        index.append(f"{name}\n  License: {terms}\n  Source: {package['repository'] or 'crates.io'}")
        if package["authors"]:
            index.append(f"  Authors: {', '.join(package['authors'])}")
        index.append(f"  Text: {', '.join(f'[{n}]' for n in sorted(set(numbers)))}")
        if not numbers:
            missing.append(f"{name} ({terms})")
    body = [
        "Third-party software in Paper Factory",
        "",
        "Each package below keeps its own license. Numbers refer to the texts that follow.",
        "The Rust standard library notices are in rust-standard-library.html.",
        "Font and icon notices are in the assets folder.",
        "",
        *index,
    ]
    for text, number in texts.items():
        body += ["", "=" * 78, f"[{number}]", "", text]
    if missing:
        sys.exit("Add these license texts to packaging/licenses: " + ", ".join(missing))
    return "\n".join(body) + "\n"


def main():
    target = re.search(r"^host: (.+)$", output("rustc", "-vV"), re.MULTILINE)[1]
    app, dependencies = packages(target)
    text = notices(dependencies)
    # Panic locations would otherwise show the builder's home folder.
    cargo_home = os.environ.get("CARGO_HOME") or Path.home() / ".cargo"
    flags = [f"--remap-path-prefix={cargo_home}=cargo", f"--remap-path-prefix={ROOT}=paper-factory"]
    subprocess.run(
        ["cargo", "build", "--release", "--locked"],
        cwd=ROOT,
        check=True,
        env={**os.environ, "CARGO_ENCODED_RUSTFLAGS": "\x1f".join(flags)},
    )

    metadata = json.loads(
        output("cargo", "metadata", "--locked", "--no-deps", "--format-version", "1")
    )
    system = {"win32": "windows", "darwin": "macos"}.get(sys.platform, sys.platform)
    machine = {"amd64": "x64", "x86_64": "x64", "aarch64": "arm64"}.get(
        platform.machine().lower(), platform.machine().lower()
    )
    name = f"paper-factory-{app['version']}-{system}-{machine}"
    destination = Path(metadata["target_directory"]) / "package"
    folder = destination / name
    if folder.exists():
        shutil.rmtree(folder)
    licenses = folder / "licenses"
    (licenses / "assets").mkdir(parents=True)

    binary = "paper-factory.exe" if system == "windows" else "paper-factory"
    shutil.copy2(Path(metadata["target_directory"]) / "release" / binary, folder)
    shutil.copy2(ROOT / "LICENSE", folder / "LICENSE.txt")
    shutil.copy2(ROOT / "src/ui/LICENSE-APACHE", licenses / "assets/gpui-deck-ui-Apache-2.0.txt")
    for path in (ROOT / "src/ui/preset/assets").glob("*-LICENSE.txt"):
        shutil.copy2(path, licenses / "assets")
    sysroot = Path(output("rustc", "--print", "sysroot").strip())
    shutil.copy2(
        sysroot / "share/doc/rust/COPYRIGHT-library.html", licenses / "rust-standard-library.html"
    )
    (licenses / "THIRD-PARTY-NOTICES.txt").write_text(text, encoding="utf-8", newline="\n")

    archive = destination / f"{name}.zip"
    with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED) as bundle:
        for path in sorted(folder.rglob("*")):
            if path.is_file():
                bundle.write(path, path.relative_to(destination))
    digest = hashlib.sha256(archive.read_bytes()).hexdigest()
    (destination / f"{name}.zip.sha256").write_text(
        f"{digest}  {archive.name}\n", encoding="ascii", newline="\n"
    )

    print(f"{archive}\nsha256 {digest}\n{len(dependencies)} packages")


if __name__ == "__main__":
    main()
