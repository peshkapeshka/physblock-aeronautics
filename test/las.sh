#!/bin/bash
P=${AERO_TMP:?рабочая папка}; c=$P/c.sh; N=physblock_aeronautics
q(){ timeout 10 $c command "$1" | grep -o '"chat.*' | cut -c9-${2:-190}; }
s(){ q "setblock $1" >/dev/null; }
is(){ local r; r=$(q "execute if block $2"); echo "$1: $(echo "$r" | grep -qiE 'пройден|passed|успеш' && echo ДА || echo "нет ($r)")"; }
q "gamemode spectator @s" >/dev/null; q "time set noon" >/dev/null; q "physblock purge" >/dev/null; q "kill @e[type=!player]" >/dev/null; q "clear @s" >/dev/null
q "tp @s 104.5 150 110.5" >/dev/null; q "fill 97 141 97 111 150 111 air" >/dev/null
s "100 141 104 $N:laser_pointer[facing=east]"; s "107 141 104 $N:laser_sensor[facing=west,target=wall]"; s "107 141 105 redstone_wire"
s "99 141 104 redstone_block"; sleep 1
echo "== указка → датчик"; is "сигнал 15" "107 141 105 redstone_wire[power=15]"
s "103 141 104 stone"; sleep 0.7; is "блок закрыл, 0" "107 141 105 redstone_wire[power=0]"; s "103 141 104 air"; sleep 0.7
q "summon armor_stand 103.5 141 104.5" >/dev/null; sleep 0.7; is "существо закрыло, 0" "107 141 105 redstone_wire[power=0]"; q "kill @e[type=armor_stand]" >/dev/null; sleep 0.7
is "снова 15" "107 141 105 redstone_wire[power=15]"
q "data merge block 107 141 104 {PbFilter:{Filter:[{id:\"minecraft:red_dye\",count:1}]}}" >/dev/null; sleep 0.7; is "чужой цвет, 0" "107 141 105 redstone_wire[power=0]"
q "data merge block 100 141 104 {PbColor:16711680}" >/dev/null; sleep 0.7; is "красный к красному, 15" "107 141 105 redstone_wire[power=15]"
echo "== оптический"; s "100 141 108 $N:optical_sensor[facing=east,target=wall]"; s "100 141 109 redstone_wire"; sleep 0.7; is "пусто, 0" "100 141 109 redstone_wire[power=0]"
s "105 141 108 stone"; sleep 0.7; is "камень в 4 блоках, 11" "100 141 109 redstone_wire[power=11]"
q "data merge block 100 141 108 {PbFilter:{Filter:[{id:\"minecraft:dirt\",count:1}]}}" >/dev/null; sleep 0.7; is "фильтр земля, 0" "100 141 109 redstone_wire[power=0]"
q "data merge block 100 141 108 {PbFilter:{Filter:[{id:\"minecraft:stone\",count:1}]}}" >/dev/null; sleep 0.7; is "фильтр камень, 11" "100 141 109 redstone_wire[power=11]"
$c camera pose 103.5 145.5 98.5 0 42 >/dev/null; sleep 0.7; $c screenshot $P/l0.png >/dev/null
echo "== сквозь постройку"; q "fill 103 141 107 104 142 109 oak_planks" >/dev/null; q "data merge block 100 141 108 {PbFilter:{Filter:[]}}" >/dev/null
q "physblock assemble 103 141 107 104 142 109"; sleep 1; is "постройка в 2 блоках, 14 или 13" "100 141 109 redstone_wire[power=13]"
q "physblock purge" >/dev/null; sleep 0.5
echo "== указка на постройке"; q "fill 97 141 97 111 150 111 air" >/dev/null; q "fill 100 141 101 102 141 103 oak_planks" >/dev/null; s "102 142 102 $N:laser_pointer[facing=east]"; s "101 142 102 redstone_block"
s "108 142 102 $N:laser_sensor[facing=west,target=wall]"; s "108 141 102 stone"; s "108 141 103 stone"; s "108 142 103 redstone_wire"; q "physblock assemble 100 141 101 102 142 103"; sleep 1.5; is "сигнал в мир 15" "108 142 103 redstone_wire[power=15]"
$c camera pose 104.5 145 97.5 0 35 >/dev/null; sleep 0.7; $c screenshot $P/l1.png >/dev/null; $c camera off >/dev/null
grep -iE 'panicked|laser_beam|pipeline' ~/.local/share/horizon/instances/pb-aero-dev/logs/latest.log | head -5 | cut -c1-260
magick $P/l0.png $P/l1.png -resize 1000x +append $P/l.png
