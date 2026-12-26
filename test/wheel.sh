#!/bin/bash
# Штурвал: за колесо мышью, вал и подшипник градус в градус, компаратор, доски, предел
P=${AERO_TMP:?рабочая папка}; cd $P; A=physblock_aeronautics; L="104 142 104"
q(){ timeout 10 ./c.sh command "$1" | sed 's/.*"chat":\[\(.*\)\],"ok.*/\1/' | cut -c1-${2:-220}; }
is(){ q "execute if block $1" | grep -q пройдена && echo да || echo нет; }
data(){ q "data get block $L $1" | grep -oE ': .*'; }
shot(){ ./c.sh screenshot $P/$1.png >/dev/null; }
for k in "physblock purge" "gamemode creative @s" "clear @s" "fill 97 141 97 118 155 111 air" "kill @e[type=item]" "setblock $L $A:steering_wheel[facing=north,on_floor=true]" "setblock 104 141 104 create:cogwheel[axis=y]" "setblock 105 141 104 $A:swivel_bearing[facing=up]" "fill 105 142 104 107 142 104 create:sail_frame[facing=up]" "setblock 104 142 105 minecraft:stone" "tp @s 104.5 141 101.6 0 0" "item replace entity @s armor.head with create:goggles"; do q "$k" >/dev/null; done; sleep .7
./c.sh look-at 104.5 142.95 104.0 >/dev/null; sleep .4; shot v1
./c.sh mouse right down >/dev/null; sleep .2; for i in 1 2 3 4 5 6; do ./c.sh mouse-move 100 0 >/dev/null; sleep .05; done; sleep .3; shot v2
q "setblock 105 142 105 air" >/dev/null; echo "держат: Held$(data Held) цель$(data TargetAngle)"; ./c.sh mouse right up >/dev/null; sleep 1.8
echo "отпущен: Held$(data Held) цель$(data TargetAngle) вал дошёл$(data Angle)"; shot v3
echo "подшипник собран: $(is "105 141 104 $A:swivel_bearing[assembled=true]")"
q "item replace entity @s weapon.mainhand with minecraft:cherry_planks" >/dev/null; sleep .3; ./c.sh interact $L >/dev/null; sleep .4; echo "дерево$(data PbWood)"
q "item replace entity @s weapon.mainhand with air" >/dev/null
q "data merge block $L {TargetAngle:90f}" >/dev/null; sleep 1.5; for s in "103 142 104 west" "105 142 104 east"; do set -- $s; done
q "setblock 103 142 104 minecraft:comparator[facing=east]" >/dev/null; q "setblock 103 141 104 stone" >/dev/null; q "setblock 103 142 104 minecraft:comparator[facing=east]" >/dev/null; sleep .4; echo "компаратор с запада:$(q 'data get block 103 142 104 OutputSignal')"
q "data merge block $L {TargetAngle:-90f}" >/dev/null; sleep 2.6; echo "после −90:$(q 'data get block 103 142 104 OutputSignal') угол$(data Angle)"
./c.sh camera pose 102.4 144 101.8 -38 30 >/dev/null; sleep .3; shot v4; ./c.sh camera off >/dev/null
q "setblock $L $A:steering_wheel[facing=west,on_floor=false]" >/dev/null; q "tp @s 101.8 141 104.5 -90 0" >/dev/null; sleep .5; ./c.sh look-at 104 142.1 104.5 >/dev/null; sleep .3; shot v5
grep -c panicked game.out
magick v1.png v2.png +append a_.png; magick v3.png v4.png v5.png +append b_.png; magick a_.png -resize 1800x a_.png; magick b_.png -resize 1800x b_.png; magick a_.png b_.png -append v.png
