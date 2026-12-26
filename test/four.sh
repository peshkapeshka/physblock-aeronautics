# Правки physblock: табличка с передатчиком, следящий подшипник и разъём, пульт и приёмник аддона
P=${AERO_TMP:?рабочая папка}; cd $P; A=physblock_aeronautics
q(){ timeout 10 ./c.sh command "$1" | sed 's/.*"chat":\[\(.*\)\],"ok.*/\1/' | cut -c1-${2:-300}; }
w(){ r=$(q "$1"); case "$r" in *Неизв*|*жидал*|*еверн*|*"е удал"*) echo "!! $1 $r";; esac; }
rc(){ ./c.sh look-at $1 $2 $3 >/dev/null; sleep .4; ./c.sh mouse right down >/dev/null; sleep .1; ./c.sh mouse right up >/dev/null; sleep .5; }
for k in "gamemode creative @s" "physblock purge" "fill 97 141 97 111 155 111 air" "kill @e[type=item]" "clear @s" "tp @s 104.5 141 108.5 180 10" "setblock 102 142 103 stone" "setblock 102 142 104 $A:white_nameplate[facing=south]" "setblock 100 141 104 create:creative_motor[facing=up,rpm=p32]" "setblock 100 142 104 create:speedometer[axis_along_first=false,facing=north]" ; do w "$k"; done
w "setblock 101 142 104 create:display_link[facing=east,powered=false]{TargetOffset:[I;1,0,0],Source:{Id:\"create:kinetic_speed\"}}"
sleep 6; echo "без воска: $(q "data get block 102 142 104")"; ./c.sh key 5 tap >/dev/null; rc 101.5 142.3 104.5; sleep .5; ./c.sh screenshot n0.png >/dev/null; ./c.sh key escape tap >/dev/null
w "data merge block 102 142 104 {Name:\"abc\"}"; w "item replace entity @s hotbar.0 with honeycomb"; ./c.sh key 1 tap >/dev/null; sleep .5; rc 102.5 142.5 104.25; sleep 7; echo "с воском: $(q "data get block 102 142 104")"; q "data get block 101 142 104" 400
# следящий подшипник поднимает разъём и пружину; подшипник Create — нет
for k in "setblock 105 142 104 $A:swivel_bearing[facing=up]" "setblock 105 143 104 $A:docking_connector[facing=up]" "setblock 108 142 104 create:mechanical_bearing[facing=up]" "setblock 108 143 104 $A:docking_connector[facing=up]"; do w "$k"; done; w "tp @s 106.5 141 107.5 180 0"
./c.sh key 5 tap >/dev/null; rc 105.15 142.15 105.0; sleep 1.2; echo "следящий: $(q "execute if block 105 143 104 air")"; w "setblock 108 141 104 create:creative_motor[facing=up,rpm=p32]"; rc 108.5 142.4 105;  sleep 1; echo "Create не взял: $(q "execute if block 108 143 104 $A:docking_connector")"; ./c.sh screenshot n1.png >/dev/null
# пульт
w "setblock 103 142 106 stone"; w "setblock 103 143 106 $A:modulating_linked_receiver[facing=up]"; w "data merge block 103 143 106 {FrequencyFirst:{id:\"minecraft:diamond\",count:1}}"; w "item replace entity @s hotbar.0 with create:linked_controller"; ./c.sh key 1 tap >/dev/null; w "tp @s 103.5 142 108.5 180 0"; sleep .5; rc 103.5 143.2 106.5; ./c.sh screenshot n2.png >/dev/null; ./c.sh key w down >/dev/null; sleep .4; ./c.sh key w up >/dev/null; sleep .4; ./c.sh screenshot n3.png >/dev/null
q "data get entity @s SelectedItem" 700; q "data get block 103 143 106" 500; q "data get block 102 142 104 Name"; grep -c panicked game.out; magick n0.png n1.png +append a_.png; magick n2.png n3.png +append b_.png; magick a_.png b_.png -append -resize 1700x p.png
