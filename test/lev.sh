#!/bin/bash
# Проверка левитита: кристаллизация, парение тела, парящий предмет, текстуры.
P=${AERO_TMP:?рабочая папка}; c=$P/c.sh; A=physblock_aeronautics
q(){ $c command "$1" | grep -o '"chat.*' | cut -c9-${2:-200}; }
pos(){ q "execute as @e[type=block_display,limit=1] run data get entity @s Pos" | grep -o '\[.*\]"' ; }
clean(){ q "physblock purge" >/dev/null; q "fill 97 141 97 111 160 111 air" >/dev/null; q "kill @e[type=item]" >/dev/null; }
q "tp @s 103.5 146 97.5 0 40" >/dev/null; clean
echo "== бассейн 3x3 над магмой"
q "fill 101 141 101 105 142 105 glass" >/dev/null; q "fill 102 142 102 104 142 104 air" >/dev/null
q "setblock 103 141 103 magma_block" >/dev/null
q "fill 102 142 102 104 142 104 $A:levitite_blend"
$c screenshot $P/l1.png >/dev/null
for i in 1 2 3 4 5 6; do sleep 5; echo "$((i*5)) с:"; q "execute store result score n lev run fill 102 142 102 104 142 104 $A:levitite replace $A:levitite"; q "execute if blocks 102 142 102 104 142 104 102 142 102 all" 120; done
$c screenshot $P/l2.png >/dev/null
echo "== душевный огонь"
q "fill 102 142 102 104 142 104 air" >/dev/null; q "setblock 103 141 103 soul_soil" >/dev/null; q "setblock 103 142 103 soul_fire" >/dev/null
q "setblock 102 142 103 $A:levitite_blend" >/dev/null; sleep 15; q "execute if block 102 142 103 $A:pearlescent_levitite"
echo "== парение: 1 левитит + 5 камней"
clean; q "fill 102 148 103 104 148 104 stone" >/dev/null; q "setblock 103 148 103 $A:levitite" >/dev/null
q "physblock assemble 102 148 103 104 148 104"; for i in 1 2 3; do sleep 1; pos; done
echo "== без левитита падает"
clean; q "fill 102 148 103 104 148 104 stone" >/dev/null; q "physblock assemble 102 148 103 104 148 104" >/dev/null; for i in 1 2; do sleep 1; pos; done
echo "== предмет"
clean; q "summon item 103.5 146 103.5 {Item:{id:\"$A:levitite\",count:1},Motion:[0.2d,0.0d,0.0d]}" >/dev/null
for i in 1 2 3; do sleep 1; q "data get entity @e[type=item,limit=1] Pos"; done
echo "== текстуры"
clean; q "fill 101 141 101 104 143 101 $A:levitite" >/dev/null; q "fill 106 141 101 108 143 101 $A:pearlescent_levitite" >/dev/null
q "tp @s 104.5 142 97 0 5" >/dev/null; sleep 1.5; $c screenshot $P/l3.png >/dev/null
grep -E 'panicked|не выполнена|levitite.*(rror|WARN)' $P/game.out | tail -5 | cut -c1-300
magick $P/l1.png $P/l2.png $P/l3.png +append -resize 50% $P/lev.png
