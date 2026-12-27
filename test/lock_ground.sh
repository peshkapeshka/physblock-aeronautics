# Замок посоха у постройки, лежащей на земле: стоит ли она под толчками
P=${AERO_TMP:?рабочая папка}; cd $P
q(){ timeout 10 ./c.sh command "$1" >/dev/null; }
b(){ ./c.sh mouse left down >/dev/null; sleep .1; ./c.sh mouse left up >/dev/null; sleep .8; }
for k in "physblock purge" "gamemode creative @s" "clear @s" "fill 97 141 97 118 160 111 air" "tp @s 104.5 141 107.5 180 10" "item replace entity @s hotbar.0 with physblock_aeronautics:creative_physics_staff" "fill 103 141 102 106 141 104 iron_block" "setblock 106 142 102 gold_block" "physblock assemble 103 141 102 106 142 104"; do q "$k"; done; ./c.sh key 1 tap >/dev/null; sleep 1.2
./c.sh look-at 104.5 141.5 105 >/dev/null; sleep .4; b; ./c.sh screenshot $P/l0.png >/dev/null
for i in 1 2 3; do q "physblock push 6 8 3"; sleep .5; done; ./c.sh screenshot $P/l1.png >/dev/null
b; q "physblock push 3 8 0"; sleep .4; ./c.sh screenshot $P/l2.png >/dev/null; grep -c panicked game.out; magick l0.png l1.png l2.png +append -resize 1800x l.png
