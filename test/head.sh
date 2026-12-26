#!/bin/bash
P=${AERO_TMP:?рабочая папка}; c=$P/c.sh; A=physblock_aeronautics
q(){ $c command "$1" | grep -o '"chat.*' | cut -c9-200; }
q "fill 97 141 97 111 160 111 air" >/dev/null; q "time set noon" >/dev/null; q "tp @s 103.5 141 98.5 0 5" >/dev/null
z(){ q "summon zombie $1 141 101.5 {Rotation:[$3f,0f],NoAI:1b,equipment:{head:{id:\"$2\",count:1}}}" >/dev/null; }
z 105 $A:aviators_goggles 180; z 103.5 $A:aviators_goggles 120; z 102 create:copper_diving_helmet 180
sleep 2; $c screenshot $P/h.png >/dev/null; q "kill @e[type=zombie]" >/dev/null
magick $P/h.png -gravity center -crop 80%x60%+0+0 +repage -resize 800x $P/hc.png
grep -E 'panicked|не выполнена' $P/game.out | tail -3 | cut -c1-200; echo снято
