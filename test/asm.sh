#!/bin/bash
# «Доски + сборщик» собираются рычагом: выпал ли сборщик. Аргумент — сколько раз на каждый вид крепления
cd ${AERO_TMP:?}
q(){ timeout 10 ./c.sh command "$1" | sed 's/.*"chat":\[\(.*\)\],"ok.*/\1/' | cut -c1-${2:-160}; }
q "gamemode creative @s" >/dev/null; q "time set noon" >/dev/null
for n in $(seq ${1:-6}); do for face in floor wall; do
 for k in "physblock purge" "fill 97 141 97 111 150 111 air" "fill 102 141 103 104 141 105 oak_planks" "setblock 103 142 104 oak_planks"; do q "$k" >/dev/null; done
 if [ $face = floor ]; then at="103 142 103"; else at="103 141 102"; fi
 q "setblock $at simulated:physics_assembler[face=$face,facing=north]" >/dev/null; q "tp @s 103.5 141 100 0 0" >/dev/null; sleep .3; q "kill @e[type=item]" >/dev/null
 set -- $at; ./c.sh look-at $1.5 $2.4 $3.4 >/dev/null; sleep .15
 ./c.sh mouse right down >/dev/null; sleep .1; for i in 1 2 3 4 5 6 7 8 9 10; do ./c.sh mouse-move 0 -100 >/dev/null; sleep .04; done; sleep .2; ./c.sh mouse right up >/dev/null; sleep .8
 echo "$n $face: собран=$(q "execute if block 103 141 103 air") предмет=$(q 'data get entity @e[type=item,limit=1] Item.id')"
done; done
./c.sh screenshot $PWD/as.png >/dev/null
