#!/bin/bash
P=${AERO_TMP:?рабочая папка}; c=$P/c.sh; A=physblock_aeronautics
q(){ $c command "$1" | grep -o '"chat.*' | cut -c9-${2:-200}; }
q "fill 97 141 97 111 160 111 air" >/dev/null; q "kill @e[type=item]" >/dev/null; q "time set noon" >/dev/null
q "tp @s 103.5 141 98.5 0 5" >/dev/null
q "summon armor_stand 103.5 141 101.5 {Rotation:[180f,0f],NoGravity:1b,equipment:{head:{id:\"$A:aviators_goggles\",count:1}}}" >/dev/null
q "summon zombie 105 141 101.5 {Rotation:[180f,0f],NoAI:1b,equipment:{head:{id:\"$A:aviators_goggles\",count:1}}}" >/dev/null
sleep 2; $c screenshot $P/s1.png >/dev/null
echo "== пластинка"; q "advancement revoke @s only $A:song_of_the_sky" >/dev/null
q "setblock 103 192 98 glass" >/dev/null; q "tp @s 103.5 193 98.5 0 0" >/dev/null
q "summon item 103.5 194 103.5 {Item:{id:\"minecraft:music_disc_cat\",count:1},PickupDelay:200}" >/dev/null
for i in 1 2 3 4 5; do sleep 1; q "data get entity @e[type=item,limit=1] Item.id"; done; q "data get entity @e[type=item,limit=1] Pos"
q "tp @e[type=item,limit=1] @s" >/dev/null; sleep 7; echo "достижение: $(q "execute if entity @s[advancements={$A:song_of_the_sky=true}]" 60)"
q "setblock 103 192 98 air" >/dev/null; q "tp @s 103.5 141 98.5" >/dev/null; q "kill @e[type=armor_stand]" >/dev/null; q "kill @e[type=zombie]" >/dev/null
grep -E 'panicked|не выполнена|aviators' $P/game.out | tail -3 | cut -c1-250
