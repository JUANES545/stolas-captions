"""Prepare only the pinned public sources and portable compiler in the ignored reference tree."""
import hashlib
from pathlib import Path, PureWindowsPath
import stat
import subprocess
import tempfile
import urllib.request
import zipfile

ROOT=Path(__file__).resolve().parents[1]
REFS=ROOT/".ai-refs"
SOURCES={
    "gpui":("zed-industries/gpui","cb549019fb2982acbfc92f86cf8db6347cf2a188"),
    "gpui-kit":("longbridge/gpui-kit","5e6fdb4bd721185b574735f66b1cba4386707f07"),
}
ARCHIVE="llvm-mingw-20261202-ucrt-x86_64"
SHA="89853ceeae5863c9e69b13576d0da910b586aff5b250a3a4c2951cd71b497158"

def git(folder,*args):
    return subprocess.check_output(["git","-C",folder,*args],text=True).strip()

def main():
    subprocess.run(["git","-C",ROOT,"check-ignore","--quiet",".ai-refs/check"],check=True)
    REFS.mkdir(exist_ok=True)
    for folder,(repo,rev) in SOURCES.items():
        path=REFS/folder
        if not path.exists():
            path.mkdir()
            git(path,"init","--quiet")
            git(path,"remote","add","origin",f"https://github.com/{repo}.git")
            git(path,"fetch","--depth=1","origin",rev)
            git(path,"checkout","--detach","FETCH_HEAD")
        if git(path,"rev-parse","HEAD")!=rev or git(path,"status","--porcelain"):
            raise ValueError(f"Existing reference differs from {repo}@{rev}; left unchanged")
    tools=REFS/"tools";tools.mkdir(exist_ok=True)
    archive=tools/(ARCHIVE+".zip")
    if not archive.exists():
        url=f"https://github.com/mstorsjo/llvm-mingw/releases/download/20261202/{archive.name}"
        with tempfile.NamedTemporaryFile(dir=tools,delete=False) as f:
            part=Path(f.name)
        try:
            urllib.request.urlretrieve(url,part)
            with part.open("rb") as f:
                if hashlib.file_digest(f,"sha256").hexdigest()!=SHA:raise ValueError("Portable LLVM checksum mismatch")
            part.rename(archive)
        finally:
            part.unlink(missing_ok=True)
    with archive.open("rb") as f:
        if hashlib.file_digest(f,"sha256").hexdigest()!=SHA:raise ValueError("Portable LLVM checksum mismatch")
    dest=tools/ARCHIVE
    with zipfile.ZipFile(archive) as z:
        seen=set()
        for item in z.infolist():
            name=item.filename.rstrip("/");parts=name.split("/")
            if (parts[0]!=ARCHIVE or any(not p or p in (".","..") or p[-1] in ". " or
                PureWindowsPath(p).is_reserved() or any(c in '\\:<>|"?*' or ord(c)<32 for c in p) for p in parts)
                or name.casefold() in seen or stat.S_ISLNK(item.external_attr>>16) or item.external_attr&0x400):
                raise ValueError(f"Unsafe toolchain path: {name}")
            seen.add(name.casefold())
        if not dest.exists():
            with tempfile.TemporaryDirectory(dir=tools) as tmp:
                z.extractall(tmp)
                (Path(tmp)/ARCHIVE).rename(dest)
        else:
            for item in z.infolist():
                if item.is_dir():continue
                p=tools/item.filename
                if not p.resolve().is_relative_to(dest.resolve()):raise ValueError(p)
                with z.open(item) as a,p.open("rb") as b:
                    if hashlib.file_digest(a,"sha256").digest()!=hashlib.file_digest(b,"sha256").digest():
                        raise ValueError(f"Existing compiler differs: {p.name}")
    print("Pinned references and portable LLVM verified. No system settings changed.")
if __name__=="__main__":main()
