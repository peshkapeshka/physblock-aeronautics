#!/bin/bash
# Именные таблички: ряд, окно, ввод, краска, свечение, постройка
P=${AERO_TMP:?рабочая папка}; cd $P; A=physblock_aeronautics
q(){ timeout 10 ./c.sh command "$1" | sed 's/.*"chat":\[\(.*\)\],"ok.*/\1/' | cut -c1-${2:-300}; }
shot(){ ./c.sh screenshot $P/$1.png >/dev/null; }
rc(){ ./c.sh look-at $1 $2 $3 >/dev/null; sleep .3; ./c.sh mouse right down >/dev/null; sleep .1; ./c.sh mouse right up >/dev/null; sleep .5; }
for k in "time set day" "physblock purge" "gamemode creative @s" "clear @s" "fill 97 141 97 118 155 111 air" "kill @e[type=item]" "tp @s 104.5 142 101.5 0 0" "fill 103 142 105 105 144 105 stone" "item replace entity @s weapon.mainhand with $A:white_nameplate 8"; do q "$k" >/dev/null; done; sleep .8
rc 104.5 143.5 105; rc 104.2 143.5 104.8; rc 104.8 143.5 104.8; q "item replace entity @s weapon.mainhand with air" >/dev/null; sleep .4; rc 104.5 143.5 104.8; shot n1
./c.sh type "Seagull 7" >/dev/null; sleep .4; shot n2; ./c.sh key escape tap >/dev/null; sleep 1; shot n3
for x in 103 104 105; do echo "$x: $(q "data get block $x 143 104" 300) $(q "execute if block $x 143 104 $A:white_nameplate[position=middle]")"; done
q "item replace entity @s weapon.mainhand with red_dye" >/dev/null; sleep .4; rc 104.5 143.5 104.8; q "item replace entity @s weapon.mainhand with glow_ink_sac" >/dev/null; sleep .4; rc 103.5 143.5 104.8; sleep .5; shot n4
q "tp @s 104.5 142 100.5 0 0" >/dev/null; q "physblock assemble 103 142 104 105 144 105"; sleep 2; shot n5
grep -c panicked game.out; magick n1.png n2.png n3.png +append a_.png; magick n4.png n5.png +append b_.png; magick a_.png b_.png -append -resize 1800x n.png
