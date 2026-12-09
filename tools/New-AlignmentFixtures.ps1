param([Parameter(Mandatory)][string]$Directory)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Speech
[void][IO.Directory]::CreateDirectory($Directory)
$s = [System.Speech.Synthesis.SpeechSynthesizer]::new()
$format = [System.Speech.AudioFormat.SpeechAudioFormatInfo]::new(16000,'Sixteen','Mono')
function Speak([string]$id,[string]$culture,[string]$text) {
    $voice=$s.GetInstalledVoices()|Where-Object {$_.Enabled -and $_.VoiceInfo.Culture.Name -eq $culture}|Select-Object -First 1
    if (!$voice) { throw "Missing $culture voice" }
    $s.SelectVoice($voice.VoiceInfo.Name)
    $stream=[IO.File]::Create((Join-Path $Directory "$id.pcm"))
    try { $s.SetOutputToAudioStream($stream,$format); $s.Speak($text) }
    finally { $s.SetOutputToNull(); $stream.Dispose() }
}
try {
    $rows = foreach ($sample in @(
        @('en','en-US','The blue train arrives tomorrow morning.'),
        @('si','es-ES','Sí.'),
        @('es','es-ES','Mañana nos vemos en la estación.'),
        @('thanks','en-US','Thanks.'),
        @('repeat','es-ES','Sí, sí, quiero repetir la misma pregunta.'),
        @('loan','es-ES','El equipo de marketing prepara el software para mañana.'),
        @('quiet','es-ES','Necesito ayuda con el tren.'),
        @('punct','es-ES','¿Dónde está el café? Aquí, junto a la estación.'),
        @('english','en-US','Please open the window before the meeting.'),
        @('core','es-ES','tomamos el tren hasta Madrid'),
        @('prefix','es-ES','Después del almuerzo'),
        @('suffix','es-ES','para visitar la exposición')
    )){
        Speak @sample
        "$($sample[0])`t$($sample[2])"
    }
    [IO.File]::WriteAllLines((Join-Path $Directory 'references.tsv'),[string[]]$rows)
} finally {$s.Dispose()}
@'
import sys,struct,array
from pathlib import Path
d=Path(sys.argv[1]); refs=dict(x.split('\t',1) for x in (d/'references.tsv').read_text(encoding='utf-8-sig').splitlines())
def read(k):return (d/(k+'.pcm')).read_bytes()
def write(k,b): (d/(k+'.pcm')).write_bytes(b)
def trim(b):
    a=array.array('h');a.frombytes(b);idx=[i for i,x in enumerate(a) if abs(x)>16];return b[2*idx[0]:2*(idx[-1]+1)]
a=array.array('h');a.frombytes(read('quiet'));write('quiet',array.array('h',(round(x*.035) for x in a)).tobytes())
write('silence',bytes(32000));refs['silence']=''
write('switch',trim(read('en'))+bytes(20800)+trim(read('es')));refs['switch']=refs['en']+' '+refs['es']
write('long',trim(read('english'))+bytes(6400)+trim(read('en')));refs['long']=refs['english']+' '+refs['en']
p,m,s=map(lambda k:trim(read(k)),('prefix','core','suffix'))
write('cut',p+m+s);refs['cut']='Después del almuerzo tomamos el tren hasta Madrid para visitar la exposición'
with (d/'cases.tsv').open('w',encoding='utf8') as f:
 for k in ('en','si','es','thanks','repeat','loan','quiet','punct','english','silence','switch','long','cut'):
    # Cut the two adjacent boundary words, preserving the complete inner clause.
    lo,hi=(len(p)-1920,len(p)+len(m)+1920) if k=='cut' else (0,len(read(k)))
    print(k,lo,hi,refs[k],refs['core'] if k=='cut' else refs[k],sep='\t',file=f)
'@ | python - $Directory
if($LASTEXITCODE){throw 'Cannot prepare fixture windows'}
