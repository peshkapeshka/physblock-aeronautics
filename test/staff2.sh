# После перезахода: постройка из staff.sh всё ещё заперта; второй щелчок отпирает
P=${AERO_TMP:?рабочая папка}; cd $P
shot(){ ./c.sh screenshot $P/$1.png >/dev/null; }
sleep 2; shot p0; sleep 1.5; shot p1; ./c.sh mouse left down >/dev/null; sleep .1; ./c.sh mouse left up >/dev/null; sleep 1.5; shot p2
grep -c panicked game.out; magick p0.png p1.png p2.png +append -resize 1800x p.png
