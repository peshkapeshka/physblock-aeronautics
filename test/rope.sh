#!/bin/bash
# Сцена со скриншота: лебёдка на плато, блок за краем. Верёвка отпускается — блок должен опускаться.
P=${AERO_TMP:?рабочая папка}; cd $P
q(){ timeout 10 ./c.sh command "$1" | sed 's/.*"chat":\[\(.*\)\],"ok.*/\1/' | cut -c1-${2:-160}; }
q "clear @s" >/dev/null; q "gamemode creative @s" >/dev/null; q "physblock purge" >/dev/null
q "fill 97 141 97 118 150 111 air" >/dev/null; q "setblock 113 140 104 air" >/dev/null; sleep 11
for k in "setblock 113 140 104 stone" "setblock 113 141 104 simulated:rope_connector[facing=up,axis_along_first=true]" "setblock 108 141 104 simulated:rope_winch[facing=up,axis_along_first=true]" "item replace entity @s weapon.mainhand with simulated:rope_coupling 8" "tp @s 111.0 141 101.5 0 30"; do q "$k" >/dev/null; done; sleep .8
./c.sh interact 108 141 104 >/dev/null; sleep .5; ./c.sh interact 113 141 104 >/dev/null; sleep .5
q "data get block 108 141 104" | grep -q PbRope && echo "верёвка есть" || echo "ВЕРЁВКИ НЕТ"
q "physblock assemble 113 140 104 113 141 104"; sleep 1
