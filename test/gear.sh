#!/bin/bash
P=${AERO_TMP:?рабочая папка}; c=$P/c.sh; N=physblock_aeronautics; G=$N:directional_gearshift
q(){ timeout 10 $c command "$1" | grep -o '"chat.*' | cut -c9-${2:-190}; }
s(){ q "setblock $1" >/dev/null; }
is(){ local r; r=$(q "execute if block $2"); echo "$1: $(echo "$r" | grep -qiE 'пройден|passed|успеш' && echo ДА || echo "нет ($r)")"; }
q "gamemode creative @s" >/dev/null; q "time set noon" >/dev/null; q "physblock purge" >/dev/null; q "clear @s" >/dev/null; q "fill 97 141 97 111 150 111 air" >/dev/null
# три линии вдоль x: без сигнала, прямая, обратная; прямая сторона — север
for i in 0 1 2 3; do z=$((98+i*4)); s "100 141 $z create:creative_motor[facing=east,rpm=p16]"; s "101 141 $z $G[facing=north,axis_along_first=true]"; s "102 141 $z create:speedometer[facing=up,axis_along_first=true]"; done
s "101 141 101 redstone_block"; s "101 141 107 redstone_block"; s "101 141 109 redstone_block"; s "101 141 111 redstone_block"; sleep 1.5
is "без сигнала" "101 141 98 $G[left_powered=false,right_powered=false]"; is "прямая" "101 141 102 $G[left_powered=true,right_powered=false]"; is "обратная" "101 141 106 $G[left_powered=false,right_powered=true]"; is "обе" "101 141 110 $G[left_powered=true,right_powered=true]"
for z in 98 102 106 110; do s "103 141 $z comparator[facing=west]"; done; sleep 0.8
for z in 98 102 106 110; do q "data get block 102 141 $z" 400; done
q "tp @s 103.5 141 95.5" >/dev/null; $c camera pose 101.5 144 104 180 60 >/dev/null; sleep 0.7; $c screenshot $P/g0.png >/dev/null; $c camera pose 101.5 144 108 180 60 >/dev/null; sleep 0.7; $c screenshot $P/g1.png >/dev/null; $c camera off >/dev/null
echo "== установка"; q "fill 97 141 97 111 150 111 air" >/dev/null; q "item replace entity @s weapon.mainhand with $G 4" >/dev/null; q "tp @s 104.5 141 107.5 180 40" >/dev/null; sleep 0.4; $c interact 104 140 104 >/dev/null; sleep 0.5
is "вдоль взгляда" "104 141 104 $G[facing=west,axis_along_first=false]"
grep -iE 'panicked|Missing|Unable to' ~/.local/share/horizon/instances/pb-aero-dev/logs/latest.log | grep -i aero | head -5 | cut -c1-260
magick $P/g0.png $P/g1.png -resize 1000x +append $P/g.png
