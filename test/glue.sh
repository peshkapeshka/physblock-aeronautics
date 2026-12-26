#!/bin/bash
# Соединяющий клей: две постройки, слизь по граням, сходятся и сливаются
P=${AERO_TMP:?рабочая папка}; cd $P; A=physblock_aeronautics
q(){ timeout 10 ./c.sh command "$1" | sed 's/.*"chat":\[\(.*\)\],"ok.*/\1/' | cut -c1-${2:-300}; }
shot(){ ./c.sh screenshot $P/$1.png >/dev/null; }
rc(){ ./c.sh look-at $1 $2 $3 >/dev/null; sleep .3; ./c.sh mouse right down >/dev/null; sleep .1; ./c.sh mouse right up >/dev/null; sleep ${4:-.5}; }
for k in "time set day" "physblock purge" "gamemode creative @s" "clear @s" "fill 97 141 97 118 155 111 air" "kill @e[type=item]" "tp @s 104.5 141 101.5 0 10" "fill 101 141 104 102 142 105 oak_planks" "setblock 106 141 104 gold_block" "physblock assemble 101 141 104 102 142 105" "physblock assemble 106 141 104 106 141 104" "item replace entity @s weapon.mainhand with slime_ball 4"; do q "$k" >/dev/null; done; sleep 1.2
q "physblock info" 500
rc 103 141.5 104.5; shot g1; rc 104.5 140.99 103; shot g2; rc 103 141.5 104.5; q "tp @s 105 141 101.5 0 10" >/dev/null; sleep .6
rc 106 141.5 104.5 0; shot g3; sleep .25; shot g4; sleep 1.2; shot g5; q "physblock info" 500
q "tp @s 104.5 141 100 0 10" >/dev/null; sleep .8; shot g6
grep -c panicked game.out; magick g1.png g2.png g3.png +append a_.png; magick g4.png g5.png g6.png +append b_.png; magick a_.png b_.png -append -resize 1800x g.png
