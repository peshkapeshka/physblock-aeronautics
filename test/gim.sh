#!/bin/bash
P=${AERO_TMP:?рабочая папка}; c=$P/c.sh; N=physblock_aeronautics; G=$N:gimbal_sensor; V=$N:velocity_sensor; A=$N:altitude_sensor
q(){ timeout 10 $c command "$1" | grep -o '"chat.*' | cut -c9-${2:-190}; }
s(){ q "setblock $1" >/dev/null; }
q "gamemode creative @s" >/dev/null; q "time set noon" >/dev/null; q "weather clear" >/dev/null; q "physblock purge" >/dev/null; q "kill @e[type=!player]" >/dev/null; q "clear @s" >/dev/null
for y in 141 151; do q "fill 97 $y 97 111 $((y+9)) 111 air" >/dev/null; done
q "tp @s 104.5 141 98.5 0 20" >/dev/null
echo "== буфер"; s "102 141 101 $A[face=floor,facing=north]{high_signal:0.5f,low_signal:0.25f}"; s "106 141 101 $A[face=floor,facing=north]"
q "item replace entity @s weapon.mainhand with create:clipboard" >/dev/null; sleep 0.5
$c interact 102 141 101 | cut -c1-100; sleep 0.5; $c look-at-block 106 141 101 >/dev/null 2>&1; $c mouse left click >/dev/null; sleep 0.7
q "data get block 106 141 101 high_signal"; q "data get block 106 141 101 low_signal"
q "clear @s" >/dev/null; q "gamemode spectator @s" >/dev/null; q "tp @s 104.5 150 110.5" >/dev/null
echo "== шесть датчиков скорости"; q "fill 97 141 97 111 141 111 air" >/dev/null; s "104 143 104 stone"
for d in "105 143 104 east" "103 143 104 west" "104 144 104 up" "104 142 104 down" "104 143 105 south" "104 143 103 north"; do set -- $d; s "$1 $2 $3 $V[facing=$4]"; done
sleep 1; $c camera pose 106.6 145.4 101 40 32 >/dev/null; sleep 0.6; $c screenshot $P/g0.png >/dev/null
q "fill 97 141 97 111 150 111 air" >/dev/null
echo "== гироскоп"; q "fill 101 141 104 101 142 104 stone" >/dev/null; q "fill 101 143 103 108 143 105 oak_planks" >/dev/null; s "105 144 104 $G[axis=x]"
for d in "106 144 104" "104 144 104" "105 144 103" "105 144 105"; do s "$d redstone_lamp"; done
q "physblock assemble 101 143 103 108 144 105"; sleep 3
$c camera pose 105 148.5 99.5 0 42 >/dev/null; sleep 0.6; $c screenshot $P/g1.png >/dev/null; $c camera pose 105.6 145.2 102.6 30 50 >/dev/null; sleep 0.5; $c screenshot $P/g2.png >/dev/null; $c camera off >/dev/null
q "physblock info" 400
grep -iE 'panicked' ~/.local/share/horizon/instances/pb-aero-dev/logs/latest.log | head -3 | cut -c1-220
magick $P/g0.png $P/g1.png $P/g2.png -gravity center -crop 80%x90%+0+0 +repage -resize 800x +append $P/g.png
