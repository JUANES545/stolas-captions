"""Collect notices for the resolved Windows normal edges, not every package in the lock."""
import hashlib
import json
import re
import subprocess
import urllib.request
from pathlib import Path

KIT = "5e6fdb4bd721185b574735f66b1cba4386707f07"
UPSTREAM = {
    "accesskit": ("AccessKit/accesskit","LICENSE-MIT"),
    "accesskit_consumer": ("AccessKit/accesskit","LICENSE-MIT"),
    "accesskit_windows": ("AccessKit/accesskit","LICENSE-MIT"),
    "lyon_geom": ("nical/lyon","LICENSE-MIT"), "lyon_path": ("nical/lyon","LICENSE-MIT"),
    "profiling": ("aclysma/profiling","LICENSE-MIT"), "profiling-procmacros": ("aclysma/profiling","LICENSE-MIT"),
    "rust-i18n-support": ("longbridge/rust-i18n","LICENSE"), "rust-i18n-macro": ("longbridge/rust-i18n","LICENSE"),
    "svg_fmt": ("nical/rust_debug","LICENSE"), "taffy": ("DioxusLabs/taffy","LICENSE"),
    "zune-inflate": ("etemesi254/zune-image","LICENSE-ZLIB"),
}
def output(*args):
    return subprocess.check_output(args, encoding="utf-8").strip()

def collect(root, dest):
    manifest=root/"gpui"/"Cargo.toml"
    kit=root/".ai-refs"/"gpui-kit"
    if output("git","-C",kit,"rev-parse","HEAD")!=KIT or output("git","-C",kit,"status","--porcelain"):
        raise ValueError("GPUI Kit must match the clean pinned checkout")
    args=["--manifest-path",manifest,"--locked","--offline"]
    target="x86_64-pc-windows-gnu"
    meta=json.loads(output("cargo","metadata","--format-version","1","--filter-platform",target,*args))
    tree=output("cargo","tree","--target",target,"--edges","normal","--prefix","none","--format","{p}",*args)
    needed=set(re.findall(r"^(\S+) v(\S+)",tree,re.M))
    result=[]; source_text={}
    pattern=re.compile(r"^(?:LICENSE|LICENCE|COPYING|NOTICE|UNLICENSE)(?:$|[-_. ])",re.I)
    rust=Path(output("rustc","--print","sysroot"))/"share"/"doc"/"rust"
    def add(data):
        digest=hashlib.sha256(data).hexdigest()
        source_text[digest]=data
        return digest
    for pkg in meta["packages"]:
        name,version=pkg["name"],pkg["version"]
        if (name,version) not in needed:continue
        needed.remove((name,version))
        if name=="stolas-transcript":continue
        directory=Path(pkg["manifest_path"]).parent
        files={p for p in directory.rglob("*") if p.is_file() and pattern.match(p.name) and not p.name.endswith(".rs")}
        if pkg["license_file"]:files.add(directory/pkg["license_file"])
        if name in ("gpui-kit","gpui-kit-assets"):files.add(kit/"LICENSE-APACHE")
        records={str(p.relative_to(directory)) if p.is_relative_to(directory) else "Kit/LICENSE-APACHE":add(p.read_bytes()) for p in sorted(files)}
        if not records and name in UPSTREAM:
            repo,file=UPSTREAM[name]
            rev=json.loads((directory/".cargo_vcs_info.json").read_text())["git"]["sha1"]
            if not re.fullmatch("[0-9a-f]{40}",rev):raise ValueError(name)
            url=f"https://raw.githubusercontent.com/{repo}/{rev}/{file}"
            data=urllib.request.urlopen(url,timeout=30).read()
            if len(data)<300 or b"<html" in data.lower():raise ValueError(url)
            records[url]=add(data)
        if not records and name in ("mac","seahash"):
            # These releases declare the grant in their shipped metadata, without
            # separate license texts. Preserve the declaration/attribution verbatim.
            spdx="MIT" if name=="seahash" else "Apache-2.0"
            records["source attribution: Cargo.toml"]=add((directory/"Cargo.toml").read_bytes())
            records["source README"]=add((directory/"README.md").read_bytes())
            records[f"standard terms: {spdx}"]=add((rust/"licenses"/f"{spdx}.txt").read_bytes())
        if not records:raise ValueError(f"No notices for linked dependency {name} {version}")
        result.append(dict(name=name,version=version,license=pkg["license"],repository=pkg["repository"],authors=pkg["authors"],notices=records))
    if needed:raise ValueError(f"Unmatched dependency graph entries: {needed}")
    dest.mkdir(parents=True,exist_ok=False)
    for digest,content in source_text.items():(dest/f"{digest}.txt").write_bytes(content)
    (dest/"packages.json").write_text(json.dumps(sorted(result,key=lambda p:(p["name"],p["version"])),indent=2),encoding="utf-8")
    (dest/"Rust-standard-library.html").write_bytes((rust/"COPYRIGHT-library.html").read_bytes())
    return len(result)
