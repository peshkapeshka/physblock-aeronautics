#!/bin/bash
# Клей по граням, которые надо развернуть, и пружина между двумя постройками
P=${AERO_TMP:?рабочая папка}; cd $P; A=physblock_aeronautics
q(){ timeout 10 ./c.sh command "$1" | sed 's/.*"chat":\[\(.*\)\],"ok.*/\1/' | cut -c1-${2:-300}; }
shot(){ ./c.sh screenshot $P/$1.png >/dev/null; }
rc(){ ./c.sh look-at $1 $2 $3 >/dev/null; sleep .3; ./c.sh mouse right down >/dev/null; sleep .1; ./c.sh mouse right up >/dev/null; sleep ${4:-.5}; }
set_up(){ for k in "time set day" "physblock purge" "gamemode survival @s" "clear @s" "fill 97 141 97 118 155 111 air" "kill @e[type=item]" "tp @s 104.5 141 101.5 0 10" "fill 101 141 104 102 142 105 oak_planks" "setblock 106 141 104 carved_pumpkin[facing=north]" "physblock assemble 101 141 104 102 142 105" "physblock assemble 106 141 104 106 141 104" "item replace entity @s weapon.mainhand with $1 4"; do q "$k" >/dev/null; done; sleep 1.2; }
info(){ q "physblock info" 900 | grep -oE 'тел [0-9]+ \(движутся [0-9]+\), блоков [0-9]+' | tail -1; }
set_up slime_ball; rc 102.5 141.5 104; rc 106.5 141.5 104 0; sleep .3; shot h1; sleep 1.5; shot h2; info; q "data get entity @s SelectedItem.count" 900 | grep -oE '[0-9]+"?$' | tail -1
set_up $A:spring; rc 103 141.5 104.5; q "tp @s 105 141 101.5 0 10" >/dev/null; sleep .8; rc 106 141.5 104.5; sleep .8; q "tp @s 104.5 141 100 0 10" >/dev/null; sleep .8; shot h3; info; q "data get entity @s SelectedItem.count" 900 | grep -oE '[0-9]+"?$' | tail -1
q "gamemode creative @s" >/dev/null; grep -c panicked game.out; magick h1.png h2.png h3.png +append -resize 1800x h.png
