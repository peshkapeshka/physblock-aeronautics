#!/bin/bash
# Очки, пластинка и достижения в игре.
P=${AERO_TMP:?рабочая папка}; c=$P/c.sh; A=physblock_aeronautics
q(){ $c command "$1" | grep -o '"chat.*' | cut -c9-${2:-200}; }
q "physblock purge" >/dev/null; q "fill 97 141 97 111 160 111 air" >/dev/null; q "kill @e[type=item]" >/dev/null
q "advancement revoke @s from $A:root" >/dev/null; q "time set noon" >/dev/null
echo "== очки"; q "item replace entity @s armor.head with $A:aviators_goggles"; q "tp @s 103.5 141 98.5 0 20" >/dev/null
q "setblock 103 141 102 $A:mounted_potato_cannon[facing=east,axis_along_first=false]{Items:[{Slot:0b,id:\"minecraft:potato\",count:16}]}" >/dev/null
q "setblock 103 141 103 create:creative_motor[facing=north,rpm=p64]" >/dev/null; sleep 2; $c look-at 103.5 141.3 102 >/dev/null; sleep 1; $c screenshot $P/s1.png >/dev/null
q "setblock 103 142 102 redstone_block" >/dev/null; sleep 1.5
echo "== пластинка в облаках"; q "tp @s 103.5 193 98.5" >/dev/null; q "setblock 103 192 98 glass" >/dev/null; q "tp @s 103.5 193 98.5 0 0" >/dev/null
q "summon item 103.5 194 103.5 {Item:{id:\"minecraft:music_disc_cat\",count:1},PickupDelay:200}" >/dev/null
for i in 1 2 3 4 5; do sleep 1; q "data get entity @e[type=item,limit=1] Item.id"; done; q "data get entity @e[type=item,limit=1] Pos"
echo "== достижения"; for a in root high_fashion heavier_artillery song_of_the_sky unidentified_floating_object; do echo "$a: $(q "execute if entity @s[advancements={$A:$a=true}]" 60)"; done
q "setblock 103 192 98 air" >/dev/null; q "tp @s 103.5 141 98.5" >/dev/null
$c key f5 >/dev/null; $c key f5 >/dev/null; sleep 1; $c screenshot $P/s2.png >/dev/null; $c key f5 >/dev/null
grep -E 'panicked|не выполнена' $P/game.out | tail -3 | cut -c1-250
magick $P/s1.png $P/s2.png +append -resize 50% $P/sky.png
