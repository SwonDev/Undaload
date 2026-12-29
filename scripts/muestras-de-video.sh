#!/bin/bash
# muestras-de-video.sh carpeta : vídeos hechos con ffmpeg para las pruebas en vivo del reproductor. No baja nada.
set -euo pipefail
guiones=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$1" && cd "$1"
hacer() { ffmpeg -nostdin -v error -y "$@"; }
[ -e base.mp4 ] || hacer -f lavfi -i testsrc2=s=640x360:r=25:d=90 -f lavfi -i "sine=440:d=90" \
  -c:v libx264 -preset ultrafast -g 50 -c:a aac base.mp4
for lengua in es:Hola en:Hello; do
  for i in $(seq 0 43); do
    printf '%d\n00:%02d:%02d,000 --> 00:%02d:%02d,800\n%s %d\n\n' $((i + 1)) $((i * 2 / 60)) $((i * 2 % 60)) \
      $((i * 2 / 60)) $((i * 2 % 60 + 1)) "${lengua#*:}" "$i"
  done > "s.${lengua%:*}.srt"
done
capitulo() { printf '[CHAPTER]\nTIMEBASE=1/1\nSTART=%s\nEND=%s\ntitle=%s\n' "$@"; }
{ echo ';FFMETADATA1'; capitulo 0 12 Opening; capitulo 12 70 'El pueblo'; capitulo 70 90 Créditos; } > caps.txt
hacer -i base.mp4 -i s.es.srt -i s.en.srt -i caps.txt -map 0 -map 1 -map 2 -map_metadata 3 -c copy -c:s srt \
  -metadata:s:s:0 language=spa -metadata:s:s:1 language=eng caps.mkv
hacer -f lavfi -i sine=880:d=90 -c:a aac otro.m4a
hacer -f lavfi -i testsrc2=s=720x576:r=50:d=20 -f lavfi -i sine=440:d=20 -vf interlace,setdar=4/3 \
  -c:v mpeg2video -flags +ilme+ildct -b:v 4M -c:a ac3 -f vob entre.vob
sonido() { hacer -i base.mp4 -t 12 -map 0:v -map 0:a -c:v copy -af "pan=$1|$2" -c:a "$3" "$4"; }
sonido 5.1 'FL=c0|FR=c0|FC=c0|LFE=c0|BL=c0|BR=c0' flac cinco.mkv
sonido '5.1(side)' 'FL=c0|FR=c0|FC=c0|LFE=c0|SL=c0|SR=c0' ac3 cinco-lado.mkv
sonido 7.1 'FL=c0|FR=c0|FC=c0|LFE=c0|BL=c0|BR=c0|SL=c0|SR=c0' flac siete.mkv
# Dos episodios con la misma sintonía y el mismo cierre, cada uno en su sitio, con su códec y su volumen.
ruido() { echo "anoisesrc=r=48000:c=pink:a=0.3:s=$1:d=$2"; }
episodio() { # archivo semilla antes códec volumen
  local despues=$((230 - $3))
  hacer -f lavfi -i "color=c=navy:s=160x90:r=5:d=300" -f lavfi -i "$(ruido "$2" "$3")" -f lavfi -i "$(ruido 1001 30)" \
    -f lavfi -i "$(ruido "${2}7" "$despues")" -f lavfi -i "$(ruido 2002 40)" \
    -filter_complex "[1:a][2:a][3:a][4:a]concat=n=4:v=0:a=1,volume=$5[a]" -map 0:v -map '[a]' \
    -c:v libx264 -preset ultrafast -c:a "$4" -b:a 96k "$1"
}
episodio Serie.S01E01.mkv 11 20 aac 1
episodio Serie.S01E02.mkv 12 45 ac3 0.5
# Alguien que habla, con música debajo, y sus subtítulos. Las frases las dice el Mac.
hablado() {
  local t=20000 n=0 frases=("Buenos días a todos." "¿Has visto dónde dejé las llaves del coche?" "No, pero mira encima de la mesa."
    "Gracias." "Mañana salimos temprano, así que conviene dormir bien esta noche." "De acuerdo." "El tren llega a las ocho y media."
    "¿Y si nos quedamos un día más?" "Me parece una idea estupenda." "Entonces está decidido.")
  mkdir -p voz; : > voz/lista.txt; : > hablado.srt
  hora() { printf '%02d:%02d:%02d,%03d' $(($1 / 3600000)) $(($1 / 60000 % 60)) $(($1 / 1000 % 60)) $(($1 % 1000)); }
  hacer -f lavfi -i anullsrc=r=22050:cl=mono -t 20 voz/s.wav; echo "file s.wav" >> voz/lista.txt
  for i in "${!frases[@]}"; do say -o "voz/f$i.aiff" "${frases[$i]}"; hacer -i "voz/f$i.aiff" -ar 22050 -ac 1 "voz/f$i.wav"; done
  for i in $(seq 0 59); do
    local f=$((i * 7 % 10)) calla=$((400 + (i * i * 137) % 4200)) dura
    dura=$(ffprobe -v error -show_entries format=duration -of csv=p=0 "voz/f$f.wav" | awk '{printf "%d", $1 * 1000}')
    n=$((n + 1)); printf '%d\n%s --> %s\n%s\n\n' $n "$(hora $t)" "$(hora $((t + dura)))" "${frases[$f]}" >> hablado.srt
    [ -e "voz/c$calla.wav" ] || hacer -f lavfi -i anullsrc=r=22050:cl=mono -t "$(awk "BEGIN{print $calla/1000}")" "voz/c$calla.wav"
    printf 'file f%d.wav\nfile c%d.wav\n' $f $calla >> voz/lista.txt
    t=$((t + dura + calla))
  done
  hacer -f concat -i voz/lista.txt -f lavfi -i "sine=f=330:d=$((t / 1000)),tremolo=f=0.3:d=0.8,volume=0.3" -f lavfi \
    -i "color=c=navy:s=160x90:r=5:d=$((t / 1000))" -filter_complex "[0:a][1:a]amix=2:duration=first[a]" -map 2:v -map '[a]' \
    -c:v libx264 -preset ultrafast -c:a aac hablado.mkv
  rm -r voz
}
hablado
# Un Blu-ray sin protección, en su carpeta y en una imagen. El DVD (dvd.iso) hay que ponerlo: uno propio o de libre uso.
rm -rf disco bluray.iso
hacer -f lavfi -i testsrc2=s=1280x720:r=24:d=40 -f lavfi -i sine=440:r=48000:d=40 -c:v libx264 -preset ultrafast -g 24 -bf 0 \
  -pix_fmt yuv420p -c:a ac3 -ac 2 -streamid 0:4113 -streamid 1:4352 -mpegts_m2ts_mode 1 -f mpegts disco.m2ts
python3 "$guiones/bluray-de-muestra.py" disco.m2ts 39.5 disco && rm disco.m2ts
hdiutil makehybrid -quiet -udf -udf-volume-name MUESTRA -o bluray.iso disco
# Algo pequeño, con líneas y letras, para ver cómo se agranda.
hacer -f lavfi -i testsrc2=s=1280x720:r=24:d=6 -vf scale=426:240:flags=area,gblur=0.7 -c:v libx264 -crf 18 pequeno.mkv
# HDR10 y HLG, de luz conocida. Dolby Vision (dv84.mov) hay que ponerlo: el de las pruebas de FFmpeg vale,
# https://fate-suite.ffmpeg.org/hevc/dv84.mov
python3 "$guiones/hdr-de-muestra.py" .
