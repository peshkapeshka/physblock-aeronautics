# Посох: луч тянет, колесо меняет даль, Tab с мышью вращает, левая кнопка запирает
P=${AERO_TMP:?рабочая папка}; cd $P; A=physblock_aeronautics
q(){ timeout 10 ./c.sh command "$1" | sed 's/.*"chat":\[\(.*\)\],"ok.*/\1/' | cut -c1-${2:-300}; }
s(){ q "setblock $1" >/dev/null; }
shot(){ ./c.sh screenshot $P/$1.png >/dev/null; }
for k in "weather clear" "time set day" "physblock purge" "gamemode creative @s" "clear @s" "fill 97 141 97 118 155 111 air" "fill 97 140 97 111 140 111 stone" "tp @s 104.5 141 110.5 180 10" "item replace entity @s hotbar.0 with $A:creative_physics_staff"; do q "$k" >/dev/null; done; sleep .8; ./c.sh key 1 tap >/dev/null
s "104 141 103 gold_block"; s "105 141 103 iron_block"; q "physblock assemble 104 141 103 105 141 103"; sleep 1
./c.sh look-at 104.9 141.5 104 >/dev/null; sleep .3; shot p0
./c.sh mouse right down >/dev/null; sleep .1; ./c.sh mouse right up >/dev/null; sleep .5; for i in 1 2 3 4 5 6; do ./c.sh mouse-move 0 -60 >/dev/null; sleep .05; done; sleep 1.2; shot p1
./c.sh scroll-at 235 252 5 >/dev/null 2>&1; sleep 1; shot p2
./c.sh key tab down >/dev/null; sleep .1; for i in 1 2 3 4 5; do ./c.sh mouse-move 60 0 >/dev/null; sleep .05; done; ./c.sh key tab up >/dev/null; sleep 1; shot p3
./c.sh mouse left down >/dev/null; sleep .1; ./c.sh mouse left up >/dev/null; sleep .5; ./c.sh mouse right down >/dev/null; sleep .1; ./c.sh mouse right up >/dev/null; sleep 1.5; shot p4; sleep 1.5; shot p5
grep -c panicked game.out; magick p0.png p1.png p2.png +append a_.png; magick p3.png p4.png p5.png +append b_.png; magick a_.png b_.png -append -resize 1800x p.png
