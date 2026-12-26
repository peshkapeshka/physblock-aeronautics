#!/bin/bash
# Рычаг тяги: ручка мышью, сигнал в лампы (сбоку и сквозь опору), ключ, снятие
P=${AERO_TMP:?рабочая папка}; cd $P; A=physblock_aeronautics
q(){ timeout 10 ./c.sh command "$1" | sed 's/.*"chat":\[\(.*\)\],"ok.*/\1/' | cut -c1-${2:-160}; }
st(){ q "data get block $L State" | grep -oE '[0-9]+"?$' | tr -d '"'; }
lit(){ q "execute if block $1 minecraft:redstone_lamp[lit=true]" | grep -q пройдена && echo горит || echo темно; }
L="104 142 104"
for k in "physblock purge" "gamemode creative @s" "clear @s" "fill 97 141 97 118 150 111 air" "setblock 104 141 104 minecraft:redstone_lamp" "setblock 104 140 104 stone" "setblock 105 142 104 minecraft:redstone_lamp" "setblock $L $A:throttle_lever[face=floor,facing=south]" "tp @s 104.5 141 101.5 0 10"; do q "$k" >/dev/null; done; sleep .7
echo "до: $(st)"; ./c.sh look-at 104.5 142.2 104.5 >/dev/null; sleep .4; ./c.sh screenshot $P/l1.png >/dev/null
./c.sh mouse right down >/dev/null; sleep .2; for i in 1 2 3 4 5 6; do ./c.sh mouse-move 0 -100 >/dev/null; done; sleep .3
./c.sh screenshot $P/l2.png >/dev/null; ./c.sh mouse right up >/dev/null; sleep .4
echo "после: $(st), сбоку $(lit '105 142 104'), опора $(lit '104 141 104')"
q "data get entity @s Rotation"
q "item replace entity @s weapon.mainhand with create:wrench" >/dev/null; sleep .3; S=$(st); ./c.sh interact 104 142 104 >/dev/null; sleep .4
echo "ключ: $S -> $(st), $(q "execute if block $L $A:throttle_lever[inverted=true]")"
q "item replace entity @s weapon.mainhand with air" >/dev/null
q "data merge block $L {State:15,ChangeTimer:2}" >/dev/null; sleep .4; echo "15: опора $(lit '104 141 104')"
q "setblock $L air" >/dev/null; sleep .6; echo "снят: опора $(lit '104 141 104'), сбоку $(lit '105 142 104')"
q "setblock $L $A:throttle_lever[face=floor,facing=east]" >/dev/null; q "setblock 104 141 104 air" >/dev/null; sleep .4; echo "без опоры: $(q "execute if block $L minecraft:air")"
# хват за ручку выше клетки
q "setblock 104 141 104 stone" >/dev/null; q "setblock $L $A:throttle_lever[face=floor,facing=south]" >/dev/null; q "data merge block $L {State:7}" >/dev/null; sleep .8
./c.sh look-at 104.5 143.2 104.5 >/dev/null; sleep .4; ./c.sh screenshot $P/l3.png >/dev/null
./c.sh mouse right down >/dev/null; sleep .2; for i in 1 2 3; do ./c.sh mouse-move 0 100 >/dev/null; done; sleep .2; ./c.sh mouse right up >/dev/null; sleep .4; echo "за ручку вниз: $(st)"
# на постройке
q "setblock 104 142 105 air" >/dev/null; q "physblock assemble 104 141 104 104 142 104"; sleep 1.2; ./c.sh look-at 104.5 142.2 104.5 >/dev/null; sleep .4
./c.sh mouse right down >/dev/null; sleep .2; for i in 1 2 3 4 5 6; do ./c.sh mouse-move 0 -100 >/dev/null; done; sleep .3; ./c.sh screenshot $P/l4.png >/dev/null; ./c.sh mouse right up >/dev/null
magick l3.png l4.png +append -resize 55% l.png; grep -c panicked game.out
