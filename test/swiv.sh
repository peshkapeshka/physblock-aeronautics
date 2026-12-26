#!/bin/bash
# Поворотный подшипник: сборка шестернёй, угол, вал насквозь, свободный ход, разборка, слом
P=${AERO_TMP:?рабочая папка}; cd $P; A=physblock_aeronautics; L="104 142 104"
q(){ timeout 10 ./c.sh command "$1" | sed 's/.*"chat":\[\(.*\)\],"ok.*/\1/' | cut -c1-${2:-220}; }
is(){ q "execute if block $1" | grep -q пройдена && echo да || echo нет; }
shot(){ ./c.sh screenshot $P/$1.png >/dev/null; }
for k in "physblock purge" "gamemode creative @s" "clear @s" "fill 97 141 97 118 155 111 air" "kill @e[type=item]" "setblock $L $A:swivel_bearing[facing=up]" "fill 104 143 104 107 143 104 create:sail_frame[facing=up]" "tp @s 104.5 147 99.5 0 40"; do q "$k" >/dev/null; done; sleep .5
q "setblock 105 142 104 create:cogwheel[axis=y]" >/dev/null; q "setblock 105 141 104 create:creative_motor[facing=up,rpm=p8]" >/dev/null; sleep .3
echo "собран: $(is "$L $A:swivel_bearing[assembled=true,powered=true]"), парус из мира ушёл: $(is '106 143 104 air')"; shot w1; sleep 1.5; shot w2
q "setblock 105 141 104 air" >/dev/null; sleep .4; shot w3; sleep 1.2; shot w4
q "setblock 104 141 104 create:creative_motor[facing=up,rpm=p32]" >/dev/null; sleep .4; shot w5
echo "скорость сквозь: $(timeout 10 ./c.sh command 'physblock info' | cut -c1-300)"
q "setblock 103 142 104 minecraft:redstone_block" >/dev/null; sleep .6; echo "сигнал отпустил: $(is "$L $A:swivel_bearing[powered=false]")"
q "setblock 103 142 104 air" >/dev/null; sleep .3
q "item replace entity @s weapon.mainhand with air" >/dev/null; ./c.sh interact $L >/dev/null; sleep 2
echo "разобран: $(is "$L $A:swivel_bearing[assembled=false]"), паруса на месте: $(is '107 143 104 create:sail_frame')"; shot w6
./c.sh interact $L >/dev/null; sleep .8; echo "собран рукой: $(is "$L $A:swivel_bearing[assembled=true]")"
q "setblock $L air" >/dev/null; sleep 1.2; echo "подшипник снесён, постройка упала: $(is '107 143 104 air')"; shot w7
grep -c panicked game.out
magick w1.png w2.png w3.png +append -resize 60% wa.png; magick w4.png w5.png w6.png w7.png +append -resize 60% wb.png; magick wa.png wb.png -append -resize 1800x w.png
