#!/bin/bash
# Подшипник: сборка рукой, слом подшипника и пластины, вид вблизи, подшипник на теле
P=${AERO_TMP:?рабочая папка}; cd $P; A=physblock_aeronautics; L="104 142 104"
q(){ timeout 10 ./c.sh command "$1" | sed 's/.*"chat":\[\(.*\)\],"ok.*/\1/' | cut -c1-${2:-220}; }
is(){ q "execute if block $1" | grep -q пройдена && echo да || echo нет; }
click(){ ./c.sh look-at $1 $2 $3 >/dev/null; sleep .2; ./c.sh mouse right down >/dev/null; sleep .1; ./c.sh mouse right up >/dev/null; }
set_up(){ for k in "physblock purge" "fill 97 141 97 118 155 111 air" "kill @e[type=item]" "setblock $L $A:swivel_bearing[facing=up]" "fill 104 143 104 106 143 104 create:sail_frame[facing=up]" "setblock 105 142 104 create:cogwheel[axis=y]"; do q "$k" >/dev/null; done; sleep .4; }
q "gamemode creative @s" >/dev/null; q "clear @s" >/dev/null; set_up; q "tp @s 104.5 141 101.8 0 0" >/dev/null; sleep .4
click 104.15 142.15 104.0; sleep .8; echo "собран рукой: $(is "$L $A:swivel_bearing[assembled=true]")"
./c.sh camera pose 102.6 143.6 102.4 -40 25 >/dev/null; sleep .3; ./c.sh screenshot $P/x1.png >/dev/null
click 104.15 142.15 104.0; sleep 1; echo "разобран рукой: $(is "$L $A:swivel_bearing[assembled=false]")"; ./c.sh screenshot $P/x2.png >/dev/null
click 104.15 142.15 104.0; sleep .6; click 104.2 142.9 104.0; sleep 1; echo "разобран кликом по пластине: $(is "$L $A:swivel_bearing[assembled=false]")"
click 104.15 142.15 104.0; sleep .6; q "setblock 105 142 104 air" >/dev/null; q "setblock $L air" >/dev/null; sleep 1; ./c.sh screenshot $P/x3.png >/dev/null; q "physblock info" 500
set_up; click 104.15 142.15 104.0; sleep .6; q "gamemode survival @s" >/dev/null; q "item replace entity @s weapon.mainhand with netherite_pickaxe[enchantments={efficiency:5}]" >/dev/null
./c.sh look-at 104.2 142.9 104.0 >/dev/null; ./c.sh mouse left down >/dev/null; sleep 2.2; ./c.sh mouse left up >/dev/null; sleep .8
echo "сломана пластина, подшипник пропал: $(is "$L air")"; q 'execute as @e[type=item] run data get entity @s Item.id' 300; q "data get entity @s Inventory" 260; ./c.sh screenshot $P/x4.png >/dev/null
./c.sh camera off >/dev/null; q "gamemode creative @s" >/dev/null; grep -c panicked game.out
magick x1.png x2.png +append a_.png; magick x3.png x4.png +append b_.png; magick a_.png b_.png -append -resize 1500x x.png
