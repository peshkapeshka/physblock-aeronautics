#!/bin/bash
# Навигационный стол: предметы, сигнал, стрелка, снятие, постройка
P=${AERO_TMP:?рабочая папка}; cd $P; A=physblock_aeronautics; L="104 141 104"
q(){ timeout 10 ./c.sh command "$1" | sed 's/.*"chat":\[\(.*\)\],"ok.*/\1/' | cut -c1-${2:-200}; }
lamps(){ r=""; for d in "север 104 141 103" "юг 104 141 105" "запад 103 141 104" "восток 105 141 104"; do set -- $d; q "execute if block $2 $3 $4 minecraft:redstone_lamp[lit=true]" | grep -q пройдена && r="$r $1"; done; echo "${r:- нет}"; }
data(){ q "data get block $L $1" | grep -oE ': .*' ; }
for k in "physblock purge" "gamemode survival @s" "clear @s" "fill 97 141 97 118 150 111 air" "kill @e[type=item]" "setblock 104 141 103 minecraft:redstone_lamp" "setblock 104 141 105 minecraft:redstone_lamp" "setblock 103 141 104 minecraft:redstone_lamp" "setblock 105 141 104 minecraft:redstone_lamp" "setworldspawn 104 141 -300" "setblock $L $A:navigation_table[facing=up]" "tp @s 104.5 142 106.5 180 40" "item replace entity @s weapon.mainhand with minecraft:compass 2"; do q "$k" >/dev/null; done; sleep .8
echo "пусто:$(lamps)"; ./c.sh interact 104 141 104 >/dev/null; sleep .8
echo "компас, цель севернее:$(lamps) угол$(data RelativeAngle)"; q "data get entity @s SelectedItem.count"; ./c.sh screenshot $P/n1.png >/dev/null
q 'item replace entity @s weapon.mainhand with minecraft:compass[minecraft:lodestone_tracker={target:{dimension:"minecraft:overworld",pos:[I;118,140,104]},tracked:false}]' >/dev/null; q "setblock 118 140 104 minecraft:lodestone" >/dev/null; sleep .3; ./c.sh interact 104 141 104 >/dev/null; sleep .8
echo "магнетит на востоке:$(lamps) угол$(data RelativeAngle)"; q "clear @s minecraft:compass 0" 
q "setblock 118 140 104 stone" >/dev/null; sleep .5; echo "магнетит сломан, снова север:$(lamps)"
q 'item replace entity @s weapon.mainhand with minecraft:filled_map[minecraft:map_id=0,minecraft:map_decorations={a:{type:"minecraft:red_x",x:-500d,z:104d,rotation:0f}}]' >/dev/null; sleep .3; ./c.sh interact 104 141 104 >/dev/null; sleep .8
echo "карта, крест на западе:$(lamps) угол$(data RelativeAngle)"; ./c.sh screenshot $P/n2.png >/dev/null
q "item replace entity @s weapon.mainhand with minecraft:recovery_compass" >/dev/null; sleep .3; ./c.sh interact 104 141 104 >/dev/null; sleep .6; echo "восстановление: смерть$(data PbDeath) $(data PbDeathDim)"
q "kill @e[type=item]" >/dev/null; q "setblock $L air destroy" >/dev/null; sleep .5; q "execute as @e[type=item] run data get entity @s Item.id" 300
q "gamemode creative @s" >/dev/null; q "advancement test @s $A:thataway" ; grep -c 'panicked' game.out; grep -iE 'advancement.*(skip|no key)' game.out | tail -3 | cut -c1-200
magick n1.png n2.png +append -resize 55% n.png
