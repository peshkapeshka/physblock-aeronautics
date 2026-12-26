# 26: рука кладёт уголь в двигатель, компас на стол, картошку в пушку; 27: горелка и клапан на табличках
P=${AERO_TMP:?рабочая папка}; cd $P; A=physblock_aeronautics
q(){ timeout 10 ./c.sh command "$1" | sed 's/.*"chat":\[\(.*\)\],"ok.*/\1/' | cut -c1-${2:-300}; }
s(){ r=$(q "$1"); case "$r" in *Измен*|*Заполн*|*Призван*|*Создан*|*ризван*) ;; *) echo "? $1 -> $r";; esac; }
for k in "physblock purge" "kill @e[type=item]" "gamemode creative @s" "clear @s" "effect give @s minecraft:night_vision infinite 0 true"; do q "$k" >/dev/null; done; q "fill 97 141 97 111 155 111 air" >/dev/null
q "tp @s 104.5 143 110.5 180 20" >/dev/null
i=0; for t in white_portable_engine navigation_table mounted_potato_cannon; do x=$((99+i*5)); it=$(echo coal compass potato | cut -d' ' -f$((i+1)))
s "setblock $x 141 102 create:creative_motor[facing=up]"; s "setblock $x 142 102 create:cogwheel[axis=y]"; s "setblock $x 141 103 stone"
s "setblock $((x+2)) 142 104 $A:$t"; s "setblock $((x-1)) 142 105 create:depot"
s "setblock $x 142 103 create:mechanical_arm{PbArm:{Phase:0,Index:-1,Progress:1.0f,Points:[{X:-1,Y:0,Z:2,Take:1},{X:2,Y:0,Z:1,Take:0}]}}"
q "summon item $((x-1)).5 143.2 105.5 {Item:{id:\"minecraft:$it\",count:1}}"; i=$((i+1)); done
sleep 1; ./c.sh screenshot p0.png >/dev/null; sleep 14; ./c.sh screenshot p1.png >/dev/null
for x in 101 106 111; do q "data get block $x 142 104" 420; done
# табло
q "fill 97 141 97 111 155 111 air" >/dev/null; q "kill @e[type=item]" >/dev/null
s "fill 100 143 100 104 147 104 $A:white_envelope hollow"; s "fill 101 143 101 103 143 103 air"; s "setblock 102 141 102 $A:adjustable_burner"; q "setblock 102 140 102 redstone_block" >/dev/null
s "setblock 102 141 103 create:display_link[facing=south]{TargetOffset:[I;0,0,2],Source:{Id:\"$A:adjustable_burner\",GasDataSelection:0}}"; s "setblock 102 141 105 oak_sign[rotation=0]"
s "setblock 108 141 102 $A:steam_vent"; s "setblock 108 141 103 create:display_link[facing=south]{TargetOffset:[I;0,0,2],Source:{Id:\"$A:steam_vent\",GasDataSelection:1}}"; s "setblock 108 141 105 oak_sign[rotation=0]"
q "tp @s 105 141 110 180 5" >/dev/null; sleep 8; ./c.sh screenshot p2.png >/dev/null; echo "горелка: $(q "data get block 102 141 105 front_text.messages" 500)"; echo "клапан: $(q "data get block 108 141 105 front_text.messages" 300)"
q "data get block 102 141 102"; grep -c panicked game.out; q "setblock 102 140 102 stone" >/dev/null; magick p0.png p1.png p2.png +append -resize 2000x p.png
