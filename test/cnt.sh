#!/bin/bash
P=${AERO_TMP:?рабочая папка}; c=$P/c.sh; N=physblock_aeronautics
q(){ timeout 10 $c command "$1" | grep -o '"chat.*' | cut -c9-${2:-190}; }
s(){ q "setblock $1" >/dev/null; }
is(){ local r; r=$(q "execute if block $2"); echo "$1: $(echo "$r" | grep -qiE 'пройден|passed|успеш' && echo ДА || echo "нет ($r)")"; }
q "gamemode creative @s" >/dev/null; q "time set noon" >/dev/null; q "physblock purge" >/dev/null; q "kill @e[type=!player]" >/dev/null; q "clear @s" >/dev/null
q "tp @s 104.5 141 101.5" >/dev/null; q "fill 97 141 97 111 150 111 air" >/dev/null
A=$N:redstone_accumulator; I=$N:redstone_inductor
# facing=west: вход с запада, выход на восток
s "100 141 104 $A[facing=west]"; s "101 141 104 redstone_wire"; s "102 141 104 redstone_wire"
s "100 141 108 $I[facing=west]"; s "101 141 108 redstone_wire"
q "data merge block 100 141 104 {PbDelay:2}" >/dev/null; q "data merge block 100 141 108 {PbDelay:2}" >/dev/null
echo "== накопитель"; sleep 0.5; is "покой, 0" "101 141 104 redstone_wire[power=0]"
s "99 141 104 redstone_block"; sleep 3.5; is "сзади, набрал 15" "101 141 104 redstone_wire[power=15]"; is "состояние" "100 141 104 $A[powered=true,powering=true,side_powered=false]"
s "99 141 104 air"; sleep 0.6; is "без входа держит 15" "101 141 104 redstone_wire[power=15]"
s "100 141 105 redstone_block"; sleep 3.5; is "сбоку, спустил до 0" "101 141 104 redstone_wire[power=0]"
s "99 141 104 redstone_block"; sleep 1; is "оба входа, стоит на 0" "101 141 104 redstone_wire[power=0]"; is "состояние" "100 141 104 $A[powered=true,side_powered=true,powering=false]"
echo "== индуктор"; s "99 141 108 redstone_block"; sleep 3; is "дошёл до 15" "101 141 108 redstone_wire[power=15]"
s "99 141 108 air"; sleep 3; is "сошёл до 0" "101 141 108 redstone_wire[power=0]"
s "98 141 108 redstone_block"; s "99 141 108 redstone_wire"; q "data merge block 100 141 108 {PbDelay:0}" >/dev/null; sleep 0.8; is "промежуток 0, повторил 15" "101 141 108 redstone_wire[power=15]"
echo "== клики"; q "tp @s 100.5 141 102.5" >/dev/null; q "item replace entity @s weapon.mainhand with stick" >/dev/null; $c interact 100 141 104 >/dev/null; sleep 0.6; is "накопитель перевёрнут, 15" "101 141 104 redstone_wire[power=15]"; is "свойство" "100 141 104 $A[inverted=true,powering=true]"
q "tp @s 100.5 141 106.5" >/dev/null; $c interact 100 141 108 >/dev/null; sleep 0.6; is "индуктор перевёрнут, 0" "101 141 108 redstone_wire[power=0]"
echo "== опора"; q "fill 105 141 104 105 142 104 stone" >/dev/null; s "105 143 104 $A"; s "105 142 104 air"; sleep 0.5; is "без опоры выпал" "105 143 104 air"
s "105 141 108 $A[facing=west]"; s "104 141 108 redstone_block"; q "data merge block 105 141 108 {PbDelay:2}" >/dev/null; s "105 141 106 $A[facing=north]"; s "107 141 108 $I[facing=west]"; s "107 141 106 $I[facing=north]"; s "107 141 105 redstone_block"; sleep 3
$c camera pose 103.5 145.5 101.5 -10 45 >/dev/null; sleep 0.7; $c screenshot $P/n0.png >/dev/null
q "tp @s 105.5 141 107.2" >/dev/null; $c camera off >/dev/null; $c look-at 105.5 141.42 108.5 >/dev/null; sleep 0.6; $c screenshot $P/n1.png >/dev/null
$c mouse right down >/dev/null; sleep 0.7; $c screenshot $P/n2.png >/dev/null; $c mouse right up >/dev/null; sleep 0.5; q "data get block 105 141 108" 400
grep -iE 'panicked|Missing|Unable to' ~/.local/share/horizon/instances/pb-aero-dev/logs/latest.log | grep -i aero | head -5 | cut -c1-260
magick $P/n0.png $P/n1.png $P/n2.png -resize 900x +append $P/n.png
