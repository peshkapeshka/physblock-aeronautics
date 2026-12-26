# После перезахода: замок виден, левая снимает его
P=${AERO_TMP:?рабочая папка}; cd $P
b(){ ./c.sh mouse $1 down >/dev/null; sleep .1; ./c.sh mouse $1 up >/dev/null; sleep .8; }
F=~/.local/share/horizon/instances/pb-aero-dev/saves/aeroqa/physblock_aeronautics/staff_locks.txt
sleep 1.5; echo "после входа (1): $(grep -c . $F)"; ./c.sh screenshot p0.png >/dev/null; b left; echo "отперта (0): $(grep -c . $F)"; b right; ./c.sh screenshot p1.png >/dev/null; b right
grep -c panicked game.out; magick p0.png p1.png +append -resize 1200x p4.png
