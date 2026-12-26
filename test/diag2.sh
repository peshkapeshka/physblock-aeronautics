# Окно схемы на постройке, затем имя таблички, ряд, буфер обмена и соты
P=${AERO_TMP:?рабочая папка}; cd $P; A=physblock_aeronautics
q(){ timeout 10 ./c.sh command "$1" | sed 's/.*"chat":\[\(.*\)\],"ok.*/\1/' | cut -c1-${2:-260}; }
b(){ ./c.sh mouse $1 down >/dev/null; sleep .1; ./c.sh mouse $1 up >/dev/null; sleep .4; }
shot(){ ./c.sh screenshot $P/$1.png >/dev/null; }
at(){ ./c.sh look-at $1 $2 $3 >/dev/null; sleep .3; }
for k in "physblock purge" "gamemode creative @s" "clear @s" "fill 97 141 97 118 155 111 air" "tp @s 104.5 141 105.5 180 10" "fill 102 141 100 107 141 103 oak_planks" "fill 103 142 101 105 144 101 oak_planks" "item replace entity @s hotbar.0 with $A:contraption_diagram 9" "item replace entity @s hotbar.1 with $A:red_nameplate 9" "item replace entity @s hotbar.2 with create:clipboard" "item replace entity @s hotbar.3 with minecraft:honeycomb 9"; do q "$k" >/dev/null; done; ./c.sh key 1 tap >/dev/null; sleep .8; at 104.5 143.5 102; b right
./c.sh key 2 tap >/dev/null; sleep .2; at 103.5 141.5 104; b right; at 103.8 141.5 104.1; b right; at 105.5 141.5 104; b right
q "physblock assemble 102 141 100 107 144 103"; ./c.sh key 5 tap >/dev/null; sleep 1.5; at 104.5 143.5 102; b right; sleep 1.2; shot p0; ./c.sh ui | cut -c1-300; ./c.sh key escape tap >/dev/null; sleep .5
at 103.5 141.5 104; b right; sleep .5; shot p1; ./c.sh ui | cut -c1-500; ./c.sh type "Aurora" >/dev/null 2>&1; sleep .2; shot p2; ./c.sh key enter tap >/dev/null; sleep .8; ./c.sh ui | grep -o '"screen":"[^"]*"'; shot p3
grep -c panicked game.out; magick p0.png p1.png +append a_.png; magick p2.png p3.png +append b_.png; magick a_.png b_.png -append -resize 1800x p.png
