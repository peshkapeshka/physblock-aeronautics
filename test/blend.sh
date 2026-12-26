#!/bin/bash
P=${AERO_TMP:?рабочая папка}; c=$P/c.sh; A=physblock_aeronautics
q(){ $c command "$1" | grep -o '"chat.*' | cut -c9-${2:-170}; }
q "gamemode creative @s" >/dev/null; q "time set noon" >/dev/null; q "kill @e[type=!player]" >/dev/null
for y in 141 146; do q "fill 97 $y 97 111 $((y+4)) 111 air" >/dev/null; done
# бассейн 5x5, глубина 4
q "fill 100 141 100 106 145 106 glass" >/dev/null; q "fill 101 141 101 105 144 105 $A:levitite_blend" >/dev/null; q "fill 101 145 101 105 145 105 air" >/dev/null
echo "== блок: $(q "execute if block 103 142 103 $A:levitite_blend")"
q "gamemode survival @s" >/dev/null; q "effect clear @s" >/dev/null
echo "== игрок висит в смеси"; q "tp @s 103.5 142 103.5 0 0" >/dev/null; for i in 1 2 3; do sleep 1; q "data get entity @s Pos[1]"; done
$c screenshot $P/fog.png >/dev/null; echo "воздух:"; q "data get entity @s Air"
echo "== прыжок"; $c hold space 1.5 >/dev/null; q "data get entity @s Pos[1]"
echo "== присел"; $c hold shift 1.5 >/dev/null 2>&1; q "data get entity @s Pos[1]"
q "gamemode creative @s" >/dev/null; q "tp @s 103.5 146 98.5 0 40" >/dev/null
echo "== мобы"; q "summon cow 102.5 143 102.5" >/dev/null; sleep 1; q "data get entity @e[type=cow,limit=1] Pos[1]"; sleep 2; q "data get entity @e[type=cow,limit=1] Pos[1]"; q "data get entity @e[type=cow,limit=1] Air"
echo "== лава"; q "fill 97 141 108 101 141 110 stone" >/dev/null; q "setblock 98 142 109 lava" >/dev/null; q "setblock 99 142 109 $A:levitite_blend" >/dev/null; sleep 2
for b in obsidian calcite lava; do echo "$b: $(q "execute if block 98 142 109 $b" 60)"; done
grep -E 'panicked|не выполнена' $P/game.out | tail -3 | cut -c1-250
