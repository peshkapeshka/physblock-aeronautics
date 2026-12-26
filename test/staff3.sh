# Посох: замок наклонённой постройки снимается и ставится, вблизи блок не ломается; остаётся запертой для перезахода
P=${AERO_TMP:?рабочая папка}; cd $P
q(){ timeout 10 ./c.sh command "$1" | sed 's/.*"chat":\[\(.*\)\],"ok.*/\1/' | cut -c1-300; }
b(){ ./c.sh mouse $1 down >/dev/null; sleep .1; ./c.sh mouse $1 up >/dev/null; sleep .8; }
shot(){ ./c.sh screenshot $P/$1.png >/dev/null; }
F=~/.local/share/horizon/instances/pb-aero-dev/saves/aeroqa/physblock_aeronautics/staff_locks.txt; n(){ echo "$1: замков $(grep -c . $F)"; }
for k in "weather clear" "time set day" "physblock purge" "gamemode creative @s" "clear @s" "fill 97 141 97 118 155 111 air" "tp @s 104.5 141 106.5 180 10" "item replace entity @s hotbar.0 with physblock_aeronautics:creative_physics_staff" "setblock 104 141 103 gold_block" "setblock 105 141 103 iron_block" "physblock assemble 104 141 103 105 141 103"; do q "$k" >/dev/null; done; ./c.sh key 1 tap >/dev/null; sleep 1.2
./c.sh look-at 104.9 141.5 104 >/dev/null; sleep .4; b left; n "вблизи заперта (1)"; shot p0; b left; n "отперта (0)"
b right; for i in 1 2 3 4 5 6; do ./c.sh mouse-move 0 -60 >/dev/null; sleep .05; done; ./c.sh key tab down >/dev/null; sleep .1; for i in 1 2 3 4 5; do ./c.sh mouse-move 60 0 >/dev/null; sleep .05; done; ./c.sh key tab up >/dev/null; sleep 1
b left; n "наклонена, заперта (1)"; b left; n "отперта (0)"; sleep .5; shot p1; ./c.sh look-at 104.9 141.5 104 >/dev/null; sleep .3; b left; n "упала и заперта (1)"; shot p2
q "physblock stats"; grep -c panicked game.out; magick p0.png p1.png p2.png +append -resize 1800x p.png
