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
    parser.add_argument("--portable-notices",action="store_true",help="also collect frontend notices in the portable output")
    args=parser.parse_args()
    here=Path(__file__).resolve().parent
    root=here.parents[1]
    runtime=args.runtime.resolve(strict=True)
    exe=root/"target/release/StolasCaptions.exe"
    if not exe.is_file():raise ValueError("Build Stolas Captions first")
    pinned=json.loads((here/"runtime-sha256.json").read_text())
    build=Path(tempfile.mkdtemp(prefix="stolas-setup-",dir=root/".ai-refs"))
    sources={}
    for name,want in pinned.items():
        file=(runtime/name).resolve(strict=True)
        if not file.is_relative_to(runtime) or digest(file)!=want:raise ValueError(f"Runtime mismatch: {name}")
        sources[name]=file
    count=collect(root,build/"GpuiNotices")
    for file in (build/"GpuiNotices").iterdir():sources["licenses/GPUI/"+file.name]=file
    sources.update({"StolasCaptions.exe":exe,"README.md":root/"README.md","docs/install.md":root/"docs/install.md","docs/technical.md":root/"docs/technical.md","docs/input-and-accessibility.md":root/"gpui/input-accessibility.md","licenses/third-party.md":root/"docs/third-party.md","licenses/SiriWave-MIT.txt":root/"assets/SiriWave-MIT.txt"})
    if args.portable_notices:
        import shutil
        for name,path in sources.items():
            if name.startswith(("licenses/","docs/")) and path.resolve()!=(runtime/name).resolve():
                (runtime/name).parent.mkdir(parents=True,exist_ok=True)
                shutil.copyfile(path,runtime/name)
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
        if name=="StolasCaptions.exe":
            lines.append(f'Source: "{path}"; DestDir: "{{app}}"; DestName: "WindowTranscriber.exe"; Flags: ignoreversion; Check: PreserveAlias')
    listing=build/"files.iss";listing.write_text("\n".join(lines)+"\n",encoding="utf-8-sig")
    print(f"{count} Windows dependency notices; {len(sources)} verified files; {listing}",flush=True)
    if args.compile:
        compiler=Path(os.environ["LOCALAPPDATA"])/"Programs/Inno Setup 6/ISCC.exe"
        out=root/"dist";out.mkdir(exist_ok=True)
        artifact=out/"StolasCaptions-0.18.5-Setup-r2.exe"
        if artifact.exists():raise FileExistsError(artifact)
        probes=build/"managed-probes.iss"
        probes.write_text("\n".join(
            "  Result:=ReplacementError(Dir+'\\%s'); if Result<>0 then Exit;" % str(Path(name)).replace("'","''")
            for name in sorted(sources) if name!="StolasCaptions.exe"
        )+"\n",encoding="utf-8-sig")
        subprocess.run([compiler,"/Q",f"/DProductExeHash={checks['StolasCaptions.exe']}",f"/DFileManifest={listing}",f"/DManagedProbes={probes}",f"/DOutputPath={build}",here/"StolasCaptions.iss"],check=True)
        (build/artifact.name).rename(artifact)
        print(artifact,artifact.stat().st_size,digest(artifact))
if __name__=="__main__":main()
