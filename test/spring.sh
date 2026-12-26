#!/bin/bash
# Пружина: поставить двумя кликами, собрать один конец в тело, длина, размер, поломка
P=${AERO_TMP:?рабочая папка}; cd $P; A=physblock_aeronautics
q(){ timeout 10 ./c.sh command "$1" | sed 's/.*"chat":\[\(.*\)\],"ok.*/\1/' | cut -c1-${2:-300}; }
shot(){ ./c.sh screenshot $P/$1.png >/dev/null; }
rc(){ ./c.sh look-at $1 $2 $3 >/dev/null; sleep .3; ./c.sh mouse right down >/dev/null; sleep .1; ./c.sh mouse right up >/dev/null; sleep .5; }
for k in "time set day" "physblock purge" "gamemode creative @s" "clear @s" "fill 97 141 97 118 155 111 air" "kill @e[type=item]" "tp @s 104.5 142 101 0 10" "setblock 102 143 104 stone" "setblock 107 143 104 stone" "fill 102 141 104 102 142 104 stone" "item replace entity @s weapon.mainhand with $A:spring 4"; do q "$k" >/dev/null; done; sleep .5
rc 103 143.5 104.5; ./c.sh look-at 107 143.5 104.5 >/dev/null; sleep .4; shot s1; rc 107 143.5 104.5
for p in "103 143 104" "106 143 104"; do echo "$p: $(q "data get block $p" 400)"; done
q "tp @s 104.5 142 99.5 0 10" >/dev/null; q "physblock assemble 106 143 104 107 143 104" ; sleep 3; shot s3; q "physblock info" 600
sleep 3; shot s4; echo "мир: $(q "data get block 103 143 104" 400)"
q "tp @s 103.5 142 101.5 0 10" >/dev/null; sleep .8; rc 103.15 143.5 104.4; shot s2; echo "длина: $(q "data get block 103 143 104" 400)"
q "item replace entity @s weapon.mainhand with create:wrench" >/dev/null; rc 103.15 143.5 104.4; sleep 1.5; shot s5; echo "размер: $(q "execute if block 103 143 104 $A:spring[size=large]")"
q "physblock info" 600; q "setblock 103 143 104 air destroy" >/dev/null; sleep 2; shot s6; echo "предметов: $(q "execute if entity @e[type=item]")"
sleep 1; echo "ещё через секунду: $(q "execute if entity @e[type=item]")"; q "execute as @e[type=item,limit=3] run data get entity @s Item"; q "execute as @e[type=item,limit=3] run data get entity @s Pos"; q "physblock info" 400
grep -c panicked game.out; magick s1.png s2.png s3.png +append a_.png; magick s4.png s5.png s6.png +append b_.png; magick a_.png b_.png -append -resize 1800x s.png
