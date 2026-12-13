"""Render the launch film from private_ui, release_caption_frame and private_richedit evidence."""
import math
import sys
from fractions import Fraction
from pathlib import Path

import av
import numpy as np
from PIL import Image, ImageDraw, ImageFont

root=Path(__file__).resolve().parents[1]
src=root/'target'/'demo'
media=root/'docs'/'media'
dist=root/'dist'
media.mkdir(parents=True,exist_ok=True)
dist.mkdir(exist_ok=True)
W,H,FPS,DURATION=1280,720,24,42
ink='#f2eeeb'
coral='#f78c7d'
muted='#c3bab5'
def font(n):
    f=ImageFont.truetype(str(root/'assets/fonts/Manrope.ttf'),n)
    f.set_variation_by_axes([620 if n>=48 else 500])
    return f
title,sub,small,brand,large=map(font,(53,26,18,24,82))
def img(p): return Image.open(src/p).convert('RGB')
def panel(bg,im,box):
    x,y,w,h=box
    ratio=min(w/im.width,h/im.height)
    im=im.resize((round(im.width*ratio),round(im.height*ratio)),Image.Resampling.LANCZOS)
    bg.paste(im,(x+(w-im.width)//2,y+(h-im.height)//2))
def wave(d,x,y,w,t,amp=28):
    pts=[]
    for i in range(w):
        u=i/(w-1); v=math.sin(math.pi*u)**3
        pts.append((x+i,y+v*amp*(math.sin(19*u-t)*.65+math.sin(36*u+t*.66)*.35)))
    d.line(pts,fill=coral,width=3)
def page(head,body,label):
    b=Image.new('RGB',(W,H),'#181719');d=ImageDraw.Draw(b)
    d.text((62,38),'Stolas Captions',font=brand,fill=ink)
    d.text((1218,42),label,font=small,fill=coral,anchor='ra')
    d.text((60,86),head,font=title,fill=ink);d.text((63,163),body,font=sub,fill=muted)
    return b
def plot_station(b):
    d=ImageDraw.Draw(b);d.rounded_rectangle((62,241,1218,606),radius=18,fill='#23262c')
    d.line([(110,344),(335,344),(421,294),(690,294),(785,344),(1170,344)],fill='#8ab2aa',width=4)
    for x,y in [(205,344),(423,294),(638,294),(932,344)]:
        d.ellipse((x-8,y-8,x+8,y+8),fill='#23262c',outline='#e5ded4',width=3)
    d.text((109,266),'STATION RADIO',font=small,fill=muted)
def footer(b,text):
    ImageDraw.Draw(b).text((64,655),text,font=small,fill=muted)
def caption_frame(pair):
    p=page('Keep the original in view.' if not pair else 'Read it in both languages.',
           'Follow local playback in a floating caption strip.' if not pair else 'Spanish below English. Swap their order in Settings.',
           '02 / CAPTIONS' if not pair else '03 / TRANSLATION')
    plot_station(p); overlay=Image.frombytes('RGBA',(970,190),(src/(('bilingual' if pair else 'english')+'.rgba')).read_bytes())
    p.paste(overlay,(155,375),overlay)
    footer(p,'Synthetic station broadcast  /  Native caption rendering  /  Local speech and translation')
    return p
picker=img('station/wide.png'); compact_picker=img('station/compact.png')
native=[img(f'native-{i}.png') for i in range(4)]
def source_page(compact):
    b=page('Pick the playback source.','Capture one app and its child processes, or explicitly choose Entire PC audio.','01 / SOURCE')
    if compact:
        panel(b,compact_picker,(84,199,500,425))
        d=ImageDraw.Draw(b);d.text((622,300),'Choose a window.',font=title,fill=ink)
        d.text((625,390),'Press Start when ready.',font=sub,fill=coral)
    else:
        # Show the dialog at a readable scale, with the transcript visible behind it.
        panel(b,picker.crop((0,120,picker.width,550)),(74,204,1132,422))
    footer(b,'Stolas Captions 0.18.3  /  Synthetic windows');return b
def edit_page(i):
    b=page('Dictate into a focused field.','In Toggle mode, press F8 to start. Press it again to finish.','04 / DICTATION')
    d=ImageDraw.Draw(b);d.rounded_rectangle((72,264,1208,556),radius=12,fill='#302e32')
    d.text((104,287),'Practice notes',font=brand,fill=ink)
    panel(b,native[i],(105,343,1070,178))
    d.text((83,580),['F8   Start','First confirmed phrase','Next confirmed phrase','F8   Finish'][i],font=sub,fill=coral)
    footer(b,'Actual RichEdit receipts  /  Synthetic Spanish speech and shortcut events  /  Edited timing')
    return b
scenes=[source_page(False),source_page(True),caption_frame(False),caption_frame(True),*[edit_page(i) for i in range(4)]]
def frame(t):
    if t<4 or t>=36:
        b=Image.new('RGB',(W,H),'#181719');d=ImageDraw.Draw(b)
        wave(d,84,220,445,t*2,53);d.text((75,276),'Stolas Captions',font=large,fill=ink)
        d.text((83,405),'Playback to captions. Speech to text.' if t<4 else 'Offline captions for Windows.',font=title,fill=coral)
        d.text((84,565),'English / Spanish     ·     Windows x64' if t<4 else 'Get the Windows installer on GitHub Releases.',font=sub,fill=muted)
        return b
    cuts=[(7.5,0),(11,1),(17,2),(22.5,3),(25,4),(28.5,5),(32,6),(36,7)]
    return scenes[next(i for end,i in cuts if t<end)]
poster=page('Local captions for Windows.','Hear the original. Read English or Spanish.','PRODUCT FILM  /  0:42')
plot_station(poster); overlay=Image.frombytes('RGBA',(970,190),(src/'bilingual.rgba').read_bytes());poster.paste(overlay,(155,375),overlay)
footer(poster,'▶  Watch the product film     ·     Stolas Captions')
poster.save(media/'stolas-captions-poster.jpg',quality=87,optimize=True)

rate=48000
t=np.arange(DURATION*rate)/rate
music=np.zeros_like(t)
# Original score: a broken-chord motif and sustained bass, no samples or loops from other works.
for bar in range(14):
    base=[48,53,50,55,48,57,53][bar%7]
    for beat,iv in enumerate([0,7,14,9,7,4]):
        st=bar*3+beat*.5
        sl=slice(int(st*rate),min(len(t),int((st+1.15)*rate)))
        u=t[sl]-st; f=440*2**((base+iv+12-69)/12)
        env=(1-np.exp(-u*55))*np.exp(-u*3.6)*np.clip((1.15-u)*9,0,1)
        music[sl]+=.069*env*(np.sin(2*np.pi*f*u)+.18*np.sin(4*np.pi*f*u))
    sl=slice(bar*3*rate,(bar+1)*3*rate);u=t[sl]-bar*3
    music[sl]+=.035*np.sin(2*np.pi*440*2**((base-69)/12)*u)*np.sin(np.pi*u/3)**2
voice=np.zeros_like(t)
pcm=np.fromfile(src/'en.pcm',dtype='<i2').astype(float)/32768
speech=np.interp(np.arange(len(pcm)*3)/3,np.arange(len(pcm)),pcm)
start=round(11.25*rate);voice[start:start+len(speech)]=speech*(.55/max(.01,max(abs(speech))))
music*=1-.76*np.clip((t-11)*4,0,1)*np.clip((11.65+len(speech)/rate-t)*4,0,1)
mix=((music+voice)*np.minimum(1,t/1.1)*np.clip((DURATION-t)/1.8,0,1)).astype('float32')
out=av.open(str(dist/'StolasCaptions-product-film.mp4'),'w',options={'movflags':'+faststart'})
vs=out.add_stream('h264_nvenc',rate=FPS);vs.width=W;vs.height=H;vs.pix_fmt='yuv420p';vs.bit_rate=2500000
au=out.add_stream('aac',rate=rate);au.layout='mono';au.bit_rate=112000
for n in range(DURATION*FPS):
    im=frame(n/FPS)
    if n>(DURATION-1)*FPS: im=Image.blend(im,Image.new('RGB',im.size),min(1,(n-(DURATION-1)*FPS)/(FPS-1)))
    vf=av.VideoFrame.from_ndarray(np.asarray(im),format='rgb24');vf.pts=n;vf.time_base=Fraction(1,FPS)
    for pkt in vs.encode(vf):out.mux(pkt)
    pos=n*(rate//FPS);af=av.AudioFrame.from_ndarray(mix[pos:pos+rate//FPS][None,:],format='fltp',layout='mono')
    af.sample_rate=rate;af.pts=pos;af.time_base=Fraction(1,rate)
    for pkt in au.encode(af):out.mux(pkt)
for codec in (vs,au):
    for pkt in codec.encode():out.mux(pkt)
out.close()
print(f'h264_nvenc / AAC | {FPS*DURATION} frames | original mix peak {abs(mix).max():.3f}')
