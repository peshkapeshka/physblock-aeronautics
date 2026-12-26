P=${AERO_TMP:?рабочая папка}; cd $P
c() { ./c.sh "$@" >/dev/null; sleep 0.6; }
c key e tap; c click-at 321 143; c click-at 177 172; c mouse-move 0 0
./c.sh screenshot $P/s1.png >/dev/null
for i in 1 2 3 4 5 6 7 8; do ./c.sh scroll-at 220 240 -1 >/dev/null; done; sleep 0.6
./c.sh screenshot $P/s2.png >/dev/null
c click-at 294 172; c type envelope; ./c.sh screenshot $P/s3.png >/dev/null
./c.sh ui | grep -oE '"item":"[^"]*"' | sort | uniq -c
python3 -I - <<X
from PIL import Image
o=Image.new('RGB',(1230,450))
for n in (1,2,3): o.paste(Image.open('$P/s%d.png'%n).convert('RGB').crop((260,250,670,700)),(410*(n-1),0))
o.save('$P/tt.png')
X
