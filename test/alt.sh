#!/bin/bash
P=${AERO_TMP:?рабочая папка}; c=$P/c.sh; A=physblock_aeronautics:altitude_sensor
q(){ timeout 10 $c command "$1" | grep -o '"chat.*' | cut -c9-${2:-190}; }
q "gamemode creative @s" >/dev/null; q "time set noon" >/dev/null; q "physblock purge" >/dev/null; q "kill @e[type=!player]" >/dev/null; q "clear @s" >/dev/null
for y in 141 151; do q "fill 97 $y 97 111 $((y+9)) 111 air" >/dev/null; done
q "tp @s 104.5 141 98.5 0 20" >/dev/null
q "setblock 104 141 101 $A[face=floor,facing=north]" >/dev/null; q "setblock 105 141 101 redstone_wire" >/dev/null
q "setblock 100 142 103 stone" >/dev/null; q "setblock 100 142 102 $A[face=wall,facing=north,dial=radial]" >/dev/null
q "setblock 108 144 102 stone" >/dev/null; q "setblock 108 143 102 $A[face=ceiling,facing=north]" >/dev/null
sleep 1.5; echo "== сигнал на y=141.5 (ждём 8)"; for n in 7 8 9; do echo "$n: $(q "execute if block 105 141 101 redstone_wire[power=$n]" 60)"; done
$c camera pose 104.5 143.5 97.5 0 15 >/dev/null; sleep 0.5; $c screenshot $P/a0.png >/dev/null; $c camera off >/dev/null
echo "== окно"; $c interact 104 141 101 2>&1 | cut -c1-160; sleep 1; $c screen | cut -c1-200; $c screenshot $P/a1.png >/dev/null
$c key esc tap >/dev/null 2>&1; sleep 0.5; $c screen | cut -c1-120
echo "== отметки"; q "data merge block 104 141 101 {high_signal:0.5f,low_signal:0.25f}"; sleep 0.5; echo "полный: $(q "execute if block 105 141 101 redstone_wire[power=15]" 60)"
q "data get block 104 141 101"
grep -iE 'panicked' ~/.local/share/horizon/instances/pb-aero-dev/logs/latest.log | head -3 | cut -c1-220
magick $P/a0.png $P/a1.png -resize 900x -append $P/a.png
