#!/bin/bash
# README 이미지: 데모 촬영본(세로 1080x1920, 무음)에서 GIF(2배속)와 4단계 스트립을 만든다.
# usage: make_readme_media.sh <base.mp4>
set -eu
SRC="$1"
OUT="$(cd "$(dirname "$0")/.." && pwd)/docs/images"
mkdir -p "$OUT"
# 2배속, 폭 320, 10fps, 팔레트 최적화
ffmpeg -v error -i "$SRC" -vf "setpts=0.5*PTS,fps=10,scale=320:-2:flags=lanczos,split[a][b];[a]palettegen=max_colors=96:stats_mode=diff[p];[b][p]paletteuse=dither=bayer:bayer_scale=4" -y "$OUT/demo-x-to-docs.gif"
# 4단계: 검색 3.5s, 수집 10s, 수집 19s, 문서 27s
i=0
for t in 3.5 10 19 27; do
  ffmpeg -v error -ss "$t" -i "$SRC" -frames:v 1 -vf "crop=820:1640:130:150,scale=300:-2" -y "$OUT/_s$i.png"
  i=$((i+1))
done
ffmpeg -v error -i "$OUT/_s0.png" -i "$OUT/_s1.png" -i "$OUT/_s2.png" -i "$OUT/_s3.png" \
  -filter_complex "[0][1][2][3]hstack=inputs=4,pad=iw+30:ih+20:15:10:white" -y "$OUT/steps-x-to-docs.png"
rm -f "$OUT"/_s*.png
ls -la "$OUT"
