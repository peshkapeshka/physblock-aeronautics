#!/bin/bash
# Выброшенная пружина отскакивает; достижения за датчики и механизм
P=${AERO_TMP:?рабочая папка}; cd $P; A=physblock_aeronautics
q(){ timeout 10 ./c.sh command "$1" | sed 's/.*"chat":\[\(.*\)\],"ok.*/\1/' | cut -c1-${2:-300}; }
for k in "time set day" "physblock purge" "gamemode creative @s" "clear @s" "fill 97 141 97 118 155 111 air" "kill @e[type=item]" "tp @s 104.5 141 101.5 0 10" "advancement revoke @s from $A:no_pressure" "summon item 103.5 146 105.5 {Item:{id:\"$A:spring\",count:1},PickupDelay:32767}" "summon item 106.5 146 105.5 {Item:{id:\"minecraft:stick\",count:1},PickupDelay:32767}"; do q "$k" >/dev/null; done
for i in $(seq 16); do q "execute as @e[type=item,nbt={Item:{id:\"$A:spring\"}}] run data get entity @s Pos[1]" 400 | grep -oE "1[0-9]{2}\.[0-9]+" | tail -1 | cut -c1-6; sleep .18; done | tr "\n" " "; echo
echo палка; sleep .3; q "execute as @e[type=item,nbt={Item:{id:\"minecraft:stick\"}}] run data get entity @s Pos[1]" 400 | grep -oE '1[0-9]{2}\.[0-9]+' | tail -1
./c.sh screenshot $P/bn.png >/dev/null
q "give @s $A:gyroscopic_mechanism" >/dev/null; sleep .6
for a in velocity_sensor gimbal_sensor; do q "item replace entity @s weapon.mainhand with $A:$a" >/dev/null; sleep .3; ./c.sh look-at 104.5 140.99 103.5 >/dev/null; sleep .3; ./c.sh mouse right down >/dev/null; sleep .1; ./c.sh mouse right up >/dev/null; sleep .5; q "tp @s 102 141 101.5 0 10" >/dev/null; sleep .8; done
for a in convoluted_circumvolutions speed_is_key the_definition_of_up; do echo "$a $(q "execute if entity @s[advancements={$A:$a=true}]" 900 | grep -oE '(Проверка|Test)[^"]*' | tail -1)"; done
grep -c panicked game.out
