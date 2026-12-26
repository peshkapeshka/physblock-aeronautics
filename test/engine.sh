#!/bin/bash
# Двигатель: топливо рукой, вал, торт всполоха, компаратор, краска, вид
P=${AERO_TMP:?рабочая папка}; cd $P; A=physblock_aeronautics
q(){ timeout 10 ./c.sh command "$1" | sed 's/.*"chat":\[\(.*\)\],"ok.*/\1/' | cut -c1-${2:-300}; }
shot(){ ./c.sh screenshot $P/$1.png >/dev/null; }
use(){ q "item replace entity @s weapon.mainhand with $1" >/dev/null; sleep .4; ./c.sh interact 104 141 104 >/dev/null; sleep .6; }
data(){ q "data get block 104 141 104" 500; }
for k in "time set day" "physblock purge" "gamemode creative @s" "fill 97 141 97 118 155 111 air" "kill @e[type=item]" "tp @s 104.5 141 101 0 20" "setblock 104 141 104 $A:red_portable_engine[facing=south]" "setblock 104 141 105 create:shaft[axis=z]" "setblock 104 141 106 create:speedometer[facing=up]" "setblock 105 141 104 comparator[facing=west]" "setblock 106 141 104 redstone_lamp" "setblock 102 141 104 $A:blue_portable_engine[facing=south]{BurnTime:4000}"; do q "$k" >/dev/null; done
./c.sh look-at 104.5 141.5 104.5 >/dev/null; use "coal 5"; shot e1; sleep 1.5; echo "уголь: $(data)"; ./c.sh scroll-at 0 0 >/dev/null 2>&1
q "item replace entity @s armor.head with create:goggles" >/dev/null; use "create:blaze_cake 2"; echo "не тот предмет: $(data)"; use "coal 3"; sleep 3; shot e2
q "data merge block 104 141 104 {BurnTime:3}" >/dev/null; q "item replace block 104 141 104 container.0 with create:blaze_cake" >/dev/null; sleep 3; echo "торт: $(data)"; q "tp @s 106.8 141.5 102 50 10" >/dev/null; sleep 1; shot e3
use "green_dye"; echo "краска: $(data)"; shot e4
grep -c panicked game.out; magick e1.png e2.png +append a_.png; magick e3.png e4.png +append b_.png; magick a_.png b_.png -append -resize 1500x e.png
