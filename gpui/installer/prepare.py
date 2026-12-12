"""Audit and prepare an explicit Inno file list. Does not install or launch the app."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile
from notices import collect

def digest(path):
    with path.open("rb") as f:return hashlib.file_digest(f,"sha256").hexdigest()

def main():
    parser=argparse.ArgumentParser()
    parser.add_argument("runtime",type=Path,help="verified 0.18.0 portable-streaming directory")
    parser.add_argument("--compile",action="store_true",help="only after approval of the integrated revision")
    args=parser.parse_args()
    here=Path(__file__).resolve().parent
    root=here.parents[1]
    runtime=args.runtime.resolve(strict=True)
    exe=root/".ai-refs/probe/target/release/StolasTranscript.exe"
    if not exe.is_file():raise ValueError("Build the release preview first")
    pinned=json.loads((here/"runtime-sha256.json").read_text())
    build=Path(tempfile.mkdtemp(prefix="preview-",dir=root/".ai-refs"))
    sources={}
    for name,want in pinned.items():
        file=(runtime/name).resolve(strict=True)
        if not file.is_relative_to(runtime) or digest(file)!=want:raise ValueError(f"Runtime mismatch: {name}")
        sources[name]=file
    count=collect(root,build/"GpuiNotices")
    for file in (build/"GpuiNotices").iterdir():sources["licenses/GPUI/"+file.name]=file
    sources.update({"StolasTranscript.exe":exe,"Preview-README.md":root/"gpui/README.md","Input-and-accessibility.md":root/"gpui/input-accessibility.md","licenses/Stolas-third-party.md":root/"docs/third-party.md"})
    # Compile a closed, exact list; never include *.dll or a recursive input tree.
    checks={name:digest(path) for name,path in sorted(sources.items())}
    checks_file=build/"payload-sha256.json"
    checks_file.write_text(json.dumps(checks,indent=2),encoding="utf-8")
    sources[checks_file.name]=checks_file
    lines=[]
    for name,path in sorted(sources.items()):
        rel=Path(name)
        target="{app}" if rel.parent==Path(".") else "{app}\\"+str(rel.parent)
        lines.append(f'Source: "{path}"; DestDir: "{target}"; DestName: "{rel.name}"; Flags: ignoreversion')
    listing=build/"files.iss";listing.write_text("\n".join(lines)+"\n",encoding="utf-8-sig")
    print(f"{count} Windows dependency notices; {len(sources)} verified files; {listing}",flush=True)
    if args.compile:
        compiler=Path(os.environ["LOCALAPPDATA"])/"Programs/Inno Setup 6/ISCC.exe"
        out=root/"dist";out.mkdir(exist_ok=True)
        artifact=out/"StolasCaptions-GPUI-0.18.0-preview.3-Setup.exe"
        if artifact.exists():raise FileExistsError(artifact)
        subprocess.run([compiler,"/Q",f"/DPreviewExeHash={checks['StolasTranscript.exe']}",f"/DFileManifest={listing}",f"/DOutputPath={out}",here/"Preview.iss"],check=True)
        print(artifact,artifact.stat().st_size,digest(artifact))
if __name__=="__main__":main()
