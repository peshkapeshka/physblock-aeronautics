# Кадры подряд: насколько каждый отличается от первого в области стыка и постройки
P=${AERO_TMP:?рабочая папка}; cd $P; mkdir -p jit; rm -f jit/*.png
for i in $(seq -f %03g ${1:-40}); do ./c.sh screenshot $P/jit/$i.png >/dev/null; done
for f in jit/*.png; do magick jit/001.png $f -crop ${2:-300x260+320+30} +repage -metric AE -fuzz 8% -compare -format '%[distortion] ' info:; done; echo
