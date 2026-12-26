#!/bin/bash
P=${AERO_TMP:?рабочая папка}; c=$P/c.sh; V=physblock_aeronautics:velocity_sensor
q(){ timeout 10 $c command "$1" | cut -c1-${2:-200}; }
q "gamemode creative @s" >/dev/null; q "time set noon" >/dev/null; q "physblock purge" >/dev/null; q "kill @e[type=!player]" >/dev/null
for y in 141 151 161 171 181; do q "fill 97 $y 97 111 $((y+9)) 111 air" >/dev/null; done
q "tp @s 104.5 142 98.5 0 0" >/dev/null
# стоячие датчики на всех гранях одного камня
q "setblock 104 143 104 stone" >/dev/null
for d in "105 143 104 east" "103 143 104 west" "104 144 104 up" "104 142 104 down" "104 143 105 south" "104 143 103 north"; do set -- $d; q "setblock $1 $2 $3 $V[facing=$4]" >/dev/null; done
sleep 1; $c camera pose 107 145.5 100.5 40 28 >/dev/null; sleep 1; $c screenshot $P/v0.png >/dev/null
q "fill 97 141 97 111 150 111 air" >/dev/null
# падение: датчик на северной стене, ось вертикальна
build(){ q "setblock 104 190 104 stone" >/dev/null; q "setblock 104 190 103 $V[facing=north,axis_along_first=false]" >/dev/null; q "setblock 104 191 103 redstone_lamp" >/dev/null; q "setblock 104 189 103 redstone_lamp" >/dev/null; q "setblock 104 191 104 stone" >/dev/null; q "setblock 104 189 104 stone" >/dev/null; }
q "forceload add 97 97 111 111" >/dev/null; build; q "tp @s 104.5 175 96.5 0 0" >/dev/null; q "gamemode spectator @s" >/dev/null; sleep 1
$c camera pose 104.5 184 93.5 0 0 >/dev/null; $c screenshot $P/v1.png >/dev/null
q "physblock assemble 104 189 103 104 191 104"; sleep 0.7; $c screenshot $P/v2.png >/dev/null; sleep 4; $c camera pose 104.5 143.5 97.5 0 10 >/dev/null; sleep 0.5; $c screenshot $P/v3.png >/dev/null
$c camera off >/dev/null; q "physblock info" 400 >/dev/null
magick $P/v0.png $P/v1.png $P/v2.png $P/v3.png -gravity center -crop 80%x70%+0+0 +repage -resize 600x +append $P/v.png
grep -iE 'panicked|velocity' ~/.local/share/horizon/instances/pb-aero-dev/logs/latest.log | head -4 | cut -c1-220
