# Машинка: окно (присев, пустой рукой), снимок
P=${AERO_TMP:?рабочая папка}; cd $P; A=physblock_aeronautics
q(){ timeout 10 ./c.sh command "$1" | sed 's/.*"chat":\[\(.*\)\],"ok.*/\1/' | cut -c1-${2:-300}; }
s(){ q "setblock $1" >/dev/null; }
rc(){ ./c.sh mouse right down >/dev/null; sleep .1; ./c.sh mouse right up >/dev/null; sleep .6; }
for k in "weather clear" "time set day" "physblock purge" "gamemode creative @s" "clear @s" "fill 97 141 97 118 155 111 air" "fill 97 140 97 111 140 111 stone" "kill @e[type=item]" "tp @s 104.5 141 105.5 180 30" "item replace entity @s hotbar.1 with redstone" "item replace entity @s hotbar.2 with diamond" "item replace entity @s hotbar.3 with $A:linked_typewriter"; do q "$k" >/dev/null; done; sleep .8
s "104 141 103 $A:linked_typewriter[facing=south]"; s "106 141 103 create:redstone_link[facing=up,receiver=true]"; s "106 141 102 redstone_wire"; s "102 141 103 create:redstone_link[facing=up,receiver=false]"; sleep .5
./c.sh look-at 104.5 141.2 103.5 >/dev/null; sleep .3; ./c.sh screenshot t0.png >/dev/null
./c.sh key lshift down >/dev/null; sleep .3; rc; ./c.sh key lshift up >/dev/null; sleep .5; ./c.sh screenshot t1.png >/dev/null; ./c.sh ui | cut -c1-600
magick t0.png t1.png +append -resize 1800x t.png
