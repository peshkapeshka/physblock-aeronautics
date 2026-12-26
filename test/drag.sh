#!/bin/bash
# Ручка на постройке: крадучись держать и поднять взглядом; магнит: притягивается ли
P=${AERO_TMP:?рабочая папка}; cd $P; A=physblock_aeronautics
q(){ timeout 10 ./c.sh command "$1" | cut -c1-300; }
shot(){ ./c.sh screenshot $P/$1.png >/dev/null; }
for k in "physblock purge" "physblock gravity 11" "clear @s" "kill @e[type=item]" "gamemode creative @s" "fill 97 141 97 118 155 111 air" "tp @s 104.5 141 101 0 20" "fill 104 141 104 105 141 105 oak_planks" "setblock 104 142 104 $A:iron_handle[facing=up]" "physblock assemble 104 141 104 105 142 105"; do q "$k" >/dev/null; done; sleep 1.2
./c.sh key lshift down; sleep .3; ./c.sh look-at 104.5 142.2 104.5; sleep .3; shot d1; ./c.sh mouse right down; sleep .5; shot d2
./c.sh look-at 104.5 143.5 104.5; sleep 1.5; shot d3; ./c.sh mouse right up; ./c.sh key lshift up; sleep .8; shot d4
grep -iE 'panick|error' game.out | tail -3; magick d1.png d2.png +append a_.png; magick d3.png d4.png +append b_.png; magick a_.png b_.png -append -resize 1500x d.png
