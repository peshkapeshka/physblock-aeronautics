#!/bin/bash
# Магниты двух построек и ручка: притяжение, отталкивание, висение, перетаскивание
P=${AERO_TMP:?рабочая папка}; cd $P; A=physblock_aeronautics
q(){ timeout 10 ./c.sh command "$1" | sed 's/.*"chat":\[\(.*\)\],"ok.*/\1/' | cut -c1-${2:-260}; }
shot(){ ./c.sh screenshot $P/$1.png >/dev/null; }
me(){ q "data get entity @s Pos" | grep -oE '\[.*\]'; }
for k in "time set day" "weather clear" "physblock purge" "gamemode creative @s" "clear @s" "physblock gravity 0" "fill 97 141 97 118 155 111 air" "kill @e[type=item]" "tp @s 104.5 142 98 0 10"; do q "$k" >/dev/null; done; sleep .6
pair(){ q "fill 97 141 97 118 155 111 air" >/dev/null; q "setblock 104 142 104 $A:redstone_magnet[facing=up]" >/dev/null; q "setblock 105 142 104 redstone_block" >/dev/null; q "setblock 104 147 104 $A:redstone_magnet[facing=$1]" >/dev/null; q "setblock 105 147 104 redstone_block" >/dev/null; sleep .2; q "physblock assemble 104 147 104 105 147 104" >/dev/null; sleep $2; q "physblock info" 600; }
echo "к себе: $(pair up 1)"; shot h1; q "physblock purge" >/dev/null
echo "от себя: $(pair down 1)"; shot h2; q "physblock purge" >/dev/null; sleep 1
q "fill 97 141 97 118 155 111 air" >/dev/null; q "physblock gravity 11" >/dev/null
q "gamemode survival @s" >/dev/null; q "setblock 104 146 106 stone" >/dev/null; q "setblock 104 146 105 $A:red_handle[facing=north,axis_along_first=true]" >/dev/null; q "fill 104 141 103 104 142 103 stone" >/dev/null; q "tp @s 104.5 143 103.5 0 -30" >/dev/null; sleep .8
./c.sh look-at 104.5 146.5 105.8 >/dev/null; sleep .3; ./c.sh mouse right down >/dev/null; sleep .4; q "fill 104 141 103 104 142 103 air" >/dev/null; sleep 1; echo "висит: $(me)"; shot h3; ./c.sh mouse right up >/dev/null; sleep 1.3; echo "отпустил: $(me)"
q "gamemode creative @s" >/dev/null; q "fill 97 141 97 118 155 111 air" >/dev/null; q "fill 104 141 103 105 141 104 oak_planks" >/dev/null; q "setblock 104 142 103 $A:iron_handle[facing=up]" >/dev/null; q "tp @s 104.5 141 101 0 20" >/dev/null; q "physblock assemble 104 141 103 105 142 104" >/dev/null; sleep .8
./c.sh look-at 104.5 142.2 103.5 >/dev/null; ./c.sh key left.shift down >/dev/null; sleep .3; ./c.sh mouse right down >/dev/null; sleep .4; ./c.sh look-at 104.5 144.5 104 >/dev/null; sleep 1.4; echo "тянет: $(q 'physblock info' 600)"; shot h4; ./c.sh mouse right up >/dev/null; ./c.sh key left.shift up >/dev/null; sleep .6; echo "упала: $(q 'physblock info' 600)"
grep -c panicked game.out; magick h1.png h2.png +append a_.png; magick h3.png h4.png +append b_.png; magick a_.png b_.png -append -resize 1500x h.png
