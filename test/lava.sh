#!/bin/bash
P=${AERO_TMP:?рабочая папка}; c=$P/c.sh
q(){ timeout 10 $c command "$1" | grep -o '"chat.*' | cut -c9-170; }
q "gamemode creative @s" >/dev/null; q "tp @s 103.5 147 98.5 0 40" >/dev/null
is(){ for x in 98 99 100; do for b in calcite create:limestone obsidian lava air stone $1; do q "execute if block $x 142 109 $b" | grep -q пройдена && echo -n " $x:$b"; done; done; echo; }
for f in physblock_aeronautics:levitite_blend create:honey; do
 q "fill 97 141 107 103 143 111 stone" >/dev/null; q "fill 98 142 109 100 142 109 air" >/dev/null; q "setblock 98 142 109 lava" >/dev/null; sleep 4
 echo "--- ставлю $f"; q "setblock 100 142 109 $f" >/dev/null; sleep 2; is $f; done
