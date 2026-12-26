P=${AERO_TMP:?рабочая папка}; cd $P; A=physblock_aeronautics
q(){ timeout 10 ./c.sh command "$1" | sed 's/.*"chat":\[\(.*\)\],"ok.*/\1/' | cut -c1-${2:-300}; }
./c.sh key escape tap >/dev/null; sleep .4; q "clear @s" >/dev/null; echo "воронка: $(q "data get block 103 143 104")"; q "data get block 104 143 104" 500
q "item replace entity @s hotbar.0 with stick 4" >/dev/null; q "gamemode survival @s" >/dev/null; ./c.sh key 1 tap >/dev/null; q "fill 104 141 104 104 141 104 air" >/dev/null; q "tp @s 104.5 141 104.5 0 -90" >/dev/null; sleep .5; ./c.sh mouse right down >/dev/null; sleep .1; ./c.sh mouse right up >/dev/null; sleep .4; q "data get block 104 143 104" 500
q "gamemode creative @s" >/dev/null; q "tp @s 104.5 141 108.5 180 5" >/dev/null; q "setblock 104 141 104 create:depot" >/dev/null; q "summon item 104.5 142 104.5 {Item:{id:\"minecraft:red_wool\",count:1}}" >/dev/null; sleep 6; q "data get block 104 141 104 Items"
./c.sh key e tap >/dev/null; sleep .7; ./c.sh screenshot t0.png >/dev/null
