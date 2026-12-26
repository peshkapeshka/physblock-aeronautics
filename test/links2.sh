#!/bin/bash
# Приёмники: направление под 45°, отметки в окне, связь с постройки в мир
P=${AERO_TMP:?рабочая папка}; cd $P; A=physblock_aeronautics
q(){ timeout 10 ./c.sh command "$1" | sed 's/.*"chat":\[\(.*\)\],"ok.*/\1/' | cut -c1-${2:-220}; }
is(){ q "execute if block $1" | grep -q пройдена && echo да || echo нет; }
power(){ for i in $(seq 0 15); do [ "$(is "$1 redstone_wire[power=$i]")" = да ] && { echo $i; return; }; done; echo '?'; }
for k in "physblock purge" "fill 97 141 97 118 155 111 air" "setblock 100 141 107 $A:directional_linked_receiver[facing=up]" "setblock 101 141 107 redstone_wire" "setblock 103 145 107 stone" "setblock 104 144 107 redstone_block" "setblock 103 144 107 create:redstone_link[facing=down,receiver=false]"; do q "$k" >/dev/null; done; sleep .6
echo "направленный под 45°: $(power '101 141 107') (ждём 8)"
q "fill 97 141 97 118 155 111 air" >/dev/null
for k in "physblock gravity 0" "setblock 100 141 104 $A:modulating_linked_receiver[facing=up]" "setblock 100 141 105 redstone_wire" "data merge block 100 141 104 {MinRange:1,MaxRange:20}" "fill 105 145 104 106 145 104 oak_planks" "setblock 105 146 104 create:redstone_link[facing=up,receiver=false]" "setblock 106 146 104 redstone_block"; do q "$k" >/dev/null; done
sleep .5; echo "до сборки: $(power '100 141 105')"; q "physblock assemble 105 145 104 106 146 104"; sleep 1; echo "с постройки: $(power '100 141 105') (ждём столько же)"
q "physblock push 12 0 0" >/dev/null; sleep .7; echo "постройка отлетела: $(power '100 141 105') (ждём меньше)"
q "tp @s 100.5 142 101.8 0 40" >/dev/null; sleep .5; ./c.sh look-at 100.5 141.1 104.2 >/dev/null; sleep 1
./c.sh mouse right down >/dev/null; sleep .1; ./c.sh mouse right up >/dev/null; sleep .8; ./c.sh screenshot $P/t.png >/dev/null; ./c.sh key escape tap >/dev/null
q "physblock purge" >/dev/null; q "physblock gravity 11" >/dev/null; grep -c panicked game.out; magick t.png -crop 50%x50%+480+200 -resize 900x t.png
