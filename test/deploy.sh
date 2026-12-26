# Раздатчик: палка по шерсти на депо; удержание W на предмете Create для сравнения
P=${AERO_TMP:?рабочая папка}; cd $P; A=physblock_aeronautics
q(){ timeout 10 ./c.sh command "$1" | sed 's/.*"chat":\[\(.*\)\],"ok.*/\1/' | cut -c1-${2:-300}; }
for k in "physblock purge" "fill 97 141 97 111 155 111 air" "kill @e[type=item]" "clear @s" "tp @s 104.5 141 108.5 180 5" "setblock 104 141 104 create:depot" "setblock 104 143 104 create:deployer[facing=down,axis_along_first=false]" "setblock 104 143 105 create:creative_motor[facing=north]" "summon item 104.5 142 104.5 {Item:{id:\"minecraft:red_wool\",count:1}}"; do q "$k" >/dev/null; done; sleep 1
q "item replace entity @s hotbar.0 with stick 4" >/dev/null; ./c.sh key 1 tap >/dev/null; sleep .3; ./c.sh look-at 104.1 143.5 104.5 >/dev/null; sleep .3; ./c.sh mouse right down >/dev/null; sleep .1; ./c.sh mouse right up >/dev/null; sleep 7
q "data get block 104 141 104" 500; q "data get block 104 143 104" 400; ./c.sh screenshot d0.png >/dev/null
