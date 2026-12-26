#!/bin/bash
# Торсионная пружина и приёмники связи: углы, компаратор, сила по расстоянию и направлению, окно, связь с постройки
P=${AERO_TMP:?рабочая папка}; cd $P; A=physblock_aeronautics
q(){ timeout 10 ./c.sh command "$1" | sed 's/.*"chat":\[\(.*\)\],"ok.*/\1/' | cut -c1-${2:-220}; }
is(){ q "execute if block $1" | grep -q пройдена && echo да || echo нет; }
power(){ for i in $(seq 0 15); do [ "$(is "$1 redstone_wire[power=$i]")" = да ] && { echo $i; return; }; done; echo '?'; }
shot(){ ./c.sh screenshot $P/$1.png >/dev/null; }
for k in "time set day" "weather clear" "physblock purge" "gamemode creative @s" "clear @s" "fill 97 141 97 118 155 111 air" "kill @e[type=item]" "tp @s 104.5 142 100 0 25" \
 "setblock 106 141 104 $A:torsion_spring[facing=west]" "setblock 105 141 104 create:shaft[axis=x]" "setblock 104 141 104 create:cogwheel[axis=x]" "setblock 106 141 103 comparator[facing=south]" "setblock 107 141 104 create:creative_motor[facing=west,rpm=p16]"; do q "$k" >/dev/null; done
sleep 1.6; echo "пружина: угол $(q 'data get block 106 141 104 Angle' | grep -oE '[-0-9.]+f')"; shot t1
q "setblock 106 142 104 redstone_block" >/dev/null; q "setblock 107 141 104 air" >/dev/null; sleep .8; echo "сигнал держит: $(q 'data get block 106 141 104 Angle' | grep -oE '[-0-9.]+f')"
q "setblock 106 142 104 air" >/dev/null; sleep 1.8; echo "вернулась: $(q 'data get block 106 141 104 Angle' | grep -oE '[-0-9.]+f')"
q "fill 97 141 97 118 155 111 air" >/dev/null
for k in "setblock 100 141 104 $A:modulating_linked_receiver[facing=up]" "setblock 100 141 105 redstone_wire" "setblock 100 141 107 stone" "setblock 100 142 107 $A:directional_linked_receiver[facing=up]" "setblock 101 142 107 stone" "setblock 101 143 107 redstone_wire" "setblock 100 143 108 air" \
 "setblock 110 141 104 create:redstone_link[facing=up,receiver=false]" "setblock 110 141 105 redstone_block" "data merge block 100 141 104 {MinRange:1,MaxRange:20}"; do q "$k" >/dev/null; done; sleep .6
echo "дальномер на 10 м: $(power '100 141 105') (ждём 8)"
q "fill 110 141 104 110 141 105 air" >/dev/null; q "setblock 103 146 107 stone" >/dev/null; q "setblock 103 147 107 redstone_block" >/dev/null; q "setblock 103 145 107 create:redstone_link[facing=down,receiver=false]" >/dev/null; q "setblock 99 142 107 stone" >/dev/null;q "setblock 99 143 107 redstone_wire" >/dev/null; sleep .6
echo "направленный под 45°: $(is '100 142 107 '$A':directional_linked_receiver[powered=true]')"
q "tp @s 100.5 142 101.8 0 40" >/dev/null; sleep .5; ./c.sh look-at 100.5 141.1 104.2 >/dev/null; sleep .3; shot t2
./c.sh mouse right down >/dev/null; sleep .1; ./c.sh mouse right up >/dev/null; sleep .8; shot t3; ./c.sh key escape tap >/dev/null; sleep .4
grep -c panicked game.out; grep -iE 'error|WARN' game.out | grep -iE 'torsion|linked_rec' | head -5
magick t1.png t2.png t3.png +append -resize 2100x t.png
