"""Verify our non-solid LZMA2 payload by reading Setup bytes; never run Setup."""
import hashlib
import json
import lzma
import mmap
from pathlib import Path
import re
import sys

MARK=b"zlb\x1a"

def unfilter(block,offset):
    # Inno's optional x86 call transform restarts its instruction scan every 64 KiB.
    b=bytearray(block)
    i=0
    while m:=OPS.search(b,i,len(b)-4):
        i=m.start()+1
        if b[i+3] in (0,255):
            rel=(int.from_bytes(b[i:i+3],"little")-(offset+i+4))&0xffffff
            b[i:i+3]=rel.to_bytes(3,"little")
            if rel&0x800000:b[i+3]^=255
        i+=4
    return b

OPS=re.compile(b"[\xe8\xe9]")
def main(exe,manifest):
    wanted=json.loads(manifest.read_text())
    wanted[manifest.name]=hashlib.sha256(manifest.read_bytes()).hexdigest()
    remaining=set(wanted.values())
    with exe.open("rb") as f,mmap.mmap(f.fileno(),0,access=mmap.ACCESS_READ) as data:
        start=0
        while remaining:
            i=data.find(MARK,start)
            if i<0:break
            start=i+len(MARK)
            prop=data[start]
            if prop>28:continue
            decoder=lzma.LZMADecompressor(format=lzma.FORMAT_RAW,filters=[{"id":lzma.FILTER_LZMA2,"dict_size":(2+(prop&1))<<(prop//2+11)}])
            pos=start+1
            raw,pe=hashlib.sha256(),hashlib.sha256()
            partial=b"";offset=0;binary=None
            try:
                while not decoder.eof:
                    comp=b""
                    if decoder.needs_input:
                        comp=data[pos:pos+65536];pos+=len(comp)
                        if not comp:break
                    chunk=decoder.decompress(comp,max_length=1024*1024)
                    if binary is None and chunk:binary=chunk.startswith(b"MZ")
                    raw.update(chunk)
                    if binary:
                        buf=partial+chunk
                        n=(len(buf)//65536)*65536
                        for k in range(0,n,65536):
                            pe.update(unfilter(buf[k:k+65536],offset));offset+=65536
                        partial=buf[n:]
            except lzma.LZMAError:
                continue
            if not decoder.eof:continue
            start=pos-len(decoder.unused_data)
            remaining.discard(raw.hexdigest())
            if binary:
                pe.update(unfilter(partial,offset))
                remaining.discard(pe.hexdigest())
    if remaining:
        raise ValueError(f"No matching packed content for: {[n for n,h in wanted.items() if h in remaining]}")
    print(f"Verified packed contents of {len(wanted)} manifest entries ({len(set(wanted.values()))} distinct hashes). Setup was not executed.")
if __name__=="__main__":main(*(Path(p) for p in sys.argv[1:]))
