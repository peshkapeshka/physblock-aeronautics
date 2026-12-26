#!/bin/bash
P=${AERO_TMP:?рабочая папка}; c=$P/c.sh; q(){ $c command "$1" | cut -c1-${2:-260}; }
C=physblock_aeronautics:mounted_potato_cannon
q "time set day" >/dev/null; q "physblock purge" >/dev/null; q "fill 97 141 97 111 160 111 air" >/dev/null; q "kill @e[type=!player,distance=..40]" >/dev/null
q "tp @s 104.5 141 97.5 0 10" >/dev/null
# ствол на восток, вал поперёк (z)
q "setblock 100 141 102 $C[facing=east,axis_along_first=false]" >/dev/null
q "setblock 100 141 103 create:creative_motor[facing=north,rpm=p64]" >/dev/null
q "summon minecraft:zombie 107.5 141 102.5 {NoAI:1b,Health:20f}" >/dev/null
q "item replace entity @s armor.head with create:goggles" >/dev/null
q "give @s minecraft:potato 20" >/dev/null; q "item replace entity @s weapon.mainhand with minecraft:potato 20" >/dev/null
q "tp @s 100.5 141 99.5 0 10" >/dev/null; sleep 1
echo "зарядить:"; $c interact 100 141 102 north | grep -o '"inventory_change.*' | cut -c1-200
sleep 1.5; q "data get block 100 141 102" 600; $c look-at 100.5 141.3 102 >/dev/null; sleep 0.5; $c screenshot $P/k1.png >/dev/null
q "setblock 100 142 102 minecraft:redstone_block" >/dev/null
sleep 0.25; $c screenshot $P/k2.png >/dev/null; sleep 1.5
echo "зомби:"; q "data get entity @e[type=zombie,limit=1] Health"; q "data get block 100 141 102 PbShots"
q "setblock 100 142 102 air" >/dev/null; sleep 0.5; q "data get block 100 141 102 Items"
magick $P/k1.png $P/k2.png +append -resize 60% $P/strip.png
grep -E 'panicked|ERROR|не подключ|не выполнена|cannon' $P/game.out | tail -5 | cut -c1-300
