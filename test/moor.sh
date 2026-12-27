# Постройка на разъёме у земли: дрожь позы и крошка от ударов
P=${AERO_TMP:?рабочая папка}; cd $P; A=physblock_aeronautics
q(){ timeout 10 ./c.sh command "$1" | sed 's/.*"chat":\[\(.*\)\],"ok.*/\1/' | cut -c1-${2:-300}; }
for k in "weather clear" "time set day" "physblock purge" "gamemode creative @s" "fill 90 141 90 118 160 118 air" "fill 90 140 90 118 140 118 stone" "kill @e[type=item]" "tp @s 112.5 143.5 104.5 90 0"; do q "$k" >/dev/null; done; sleep 1
q "setblock 104 141 104 $A:docking_connector[facing=up]" >/dev/null; q "setblock 103 141 104 redstone_block" >/dev/null
q "fill 101 146 101 107 146 107 iron_block" >/dev/null; q "fill 106 147 101 107 148 103 iron_block" >/dev/null
q "setblock 104 145 104 $A:docking_connector[facing=down]" >/dev/null; q "setblock 103 145 104 redstone_block" >/dev/null
sleep 1.2; q "physblock assemble 101 144 101 107 148 107"
for i in $(seq ${1:-60}); do q "physblock info" 700 | sed 's/\\n/ /g'; done > moor.txt
./c.sh screenshot $P/moor1.png >/dev/null; sleep .3; ./c.sh screenshot $P/moor2.png >/dev/null
head -c 900 moor.txt; echo; tail -n 3 moor.txt; grep -c panicked game.out
