# Рецепты станков: оболочка из шерсти, промывка, дробление, смешивание левитита, механизм гироскопа
P=${AERO_TMP:?рабочая папка}; cd $P; A=physblock_aeronautics
q(){ timeout 10 ./c.sh command "$1" | sed 's/.*"chat":\[\(.*\)\],"ok.*/\1/' | cut -c1-${2:-300}; }
for k in "gamemode creative @s" "physblock purge" "fill 97 141 97 111 155 111 air" "kill @e[type=item]" "clear @s" "tp @s 104.5 143 110.5 180 20" \
 "setblock 104 141 104 create:depot" "setblock 104 143 104 create:deployer[facing=down,axis_along_first=false]" "setblock 104 143 105 create:creative_motor[facing=north,rpm=p128]" "setblock 103 143 104 hopper[facing=east]{Items:[{Slot:0b,id:\"minecraft:stick\",count:2}]}" \
 "setblock 107 141 104 create:depot" "setblock 107 143 104 create:deployer[facing=down,axis_along_first=false]" "setblock 107 143 105 create:creative_motor[facing=north,rpm=p128]" "setblock 106 143 104 hopper[facing=east]{Items:[{Slot:0b,id:\"create:cogwheel\",count:2}]}" \
 "setblock 100 141 104 create:basin" "setblock 100 140 104 create:blaze_burner[blaze=kindled]" "setblock 100 143 104 create:mechanical_mixer" "setblock 99 143 104 create:creative_motor[facing=east,rpm=p128]" \
 "summon item 104.5 142 104.5 {Item:{id:\"minecraft:red_wool\",count:1}}" "summon item 107.5 142 104.5 {Item:{id:\"create:iron_sheet\",count:1}}"; do r=$(q "$k"); case "$r" in *Неизв*|*Ошиб*|*еверн*|*жидал*) echo "!! $k: $r";; esac; done
sleep 7; echo "оболочка: $(q "data get block 104 141 104 Items")"; echo "гироскоп: $(q "data get block 107 141 104 Items" 500)"
q "data get block 100 141 104" 500; q "data get block 100 143 104" 400; ./c.sh screenshot m0.png >/dev/null; grep -c panicked game.out
