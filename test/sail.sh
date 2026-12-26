#!/bin/bash
# Симметричные паруса: установка парусом по парусу, перекраска (сам, сосед, всё полотно), отскок
P=${AERO_TMP:?рабочая папка}; cd $P; A=physblock_aeronautics
q(){ timeout 10 ./c.sh command "$1" | sed 's/.*"chat":\[\(.*\)\],"ok.*/\1/' | cut -c1-${2:-120}; }
is(){ q "execute if block $1 $A:$2" 40; }
for k in "physblock purge" "gamemode creative @s" "clear @s" "fill 97 141 97 118 150 111 air" "setblock 103 142 104 $A:white_symmetric_sail[axis=z]" "tp @s 103.5 141 101 0 0" "item replace entity @s weapon.mainhand with $A:white_symmetric_sail 8"; do q "$k" >/dev/null; done; sleep .5
for i in 1 2 3; do ./c.sh interact 103 142 104 >/dev/null; sleep .3; done
n=0; for x in 102 103 104; do for y in 141 142 143; do is "$x $y 104" "white_symmetric_sail[axis=z]" | grep -q пройдена && n=$((n+1)); done; done; echo "парусов после трёх кликов: $n (ждём 4)"
q "fill 101 141 104 105 143 104 $A:white_symmetric_sail[axis=z]" >/dev/null; q "item replace entity @s weapon.mainhand with minecraft:red_dye 8" >/dev/null; sleep .3
cnt(){ c=0; for x in 101 102 103 104 105; do for y in 141 142 143; do is "$x $y 104" "$1_symmetric_sail" | grep -q пройдена && c=$((c+1)); done; done; echo $c; }
./c.sh interact 103 142 104 >/dev/null; sleep .3; echo "красных после 1-го клика: $(cnt red) (ждём 1)"
./c.sh interact 103 142 104 >/dev/null; sleep .3; echo "после 2-го: $(cnt red) (ждём 2)"; ./c.sh screenshot $P/s1.png >/dev/null
q "fill 109 141 103 111 141 105 $A:blue_symmetric_sail[axis=y]" >/dev/null; q "gamemode survival @s" >/dev/null; q "tp @s 110.5 150 104.5" >/dev/null
for i in 1 2 3 4 5 6 7 8; do sleep .2; ./c.sh command "data get entity @s Pos[1]" | grep -oE '[0-9.]+d' | tr '\n' ' '; done; echo; echo "здоровье: $(q 'data get entity @s Health')"; q "gamemode creative @s" >/dev/null
./c.sh screenshot $P/s2.png >/dev/null; magick s1.png s2.png +append -resize 55% s.png
