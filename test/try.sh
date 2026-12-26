#!/bin/bash
# try.sh ПОДШИПНИК rpm [сек] — собрать вертолётик и следить за корпусом и ротором
P=${AERO_TMP:?рабочая папка}; c=$P/c.sh
$c command "physblock purge" >/dev/null; sleep 0.3
for k in "fill 97 141 97 111 160 111 air" "kill @e[type=item]" "fill 103 141 101 105 141 103 ${4:-stone}" "setblock 104 142 102 create:creative_motor[facing=up,rpm=$2]" "setblock 104 143 102 $1" "setblock 104 144 102 oak_planks" "fill 105 144 102 106 144 102 create:white_sail[facing=up]" "fill 102 144 102 103 144 102 create:white_sail[facing=up]" "fill 104 144 103 104 144 104 create:white_sail[facing=up]" "fill 104 144 100 104 144 101 create:white_sail[facing=up]" "tp @s 104.5 141 96.4 0 -10"; do $c command "$k" >/dev/null; done
sleep 0.5; $c command "physblock assemble 102 141 100 106 144 104" >/dev/null
for i in $(seq ${3:-6}); do sleep 0.3; $c command "execute as @e[type=block_display,limit=40] run data get entity @s Pos" | grep -oE '\[[-0-9.d, ]+\]' | sort | uniq -c | tr '\n' ';' | sed 's/\([0-9]\.[0-9][0-9]\)[0-9]*/\1/g'; echo; done
