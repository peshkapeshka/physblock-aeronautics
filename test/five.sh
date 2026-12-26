# Камнерезное колесо на креплении, балка у шнека, свёрла на буровой голове, раствор в сцене
P=${AERO_TMP:?рабочая папка}; cd $P; A=physblock_aeronautics
q(){ timeout 10 ./c.sh command "$1" | sed 's/.*"chat":\[\(.*\)\],"ok.*/\1/' | cut -c1-${2:-300}; }
w(){ r=$(q "$1"); case "$r" in *Неизв*|*жидал*|*еверн*|*"е удал"*) echo "!! $1 $r";; esac; }
rc(){ ./c.sh look-at $1 $2 $3 >/dev/null; sleep .4; ./c.sh mouse right down >/dev/null; sleep .1; ./c.sh mouse right up >/dev/null; sleep .5; }
for k in "gamemode creative @s" "physblock purge" "fill 97 141 97 111 155 111 air" "kill @e[type=item]" "clear @s" "tp @s 103.5 141 108 180 10" "item replace entity @s hotbar.0 with $A:rockcutting_wheel" "setblock 102 142 104 offroad:wheel_mount[facing=south]" "setblock 106 142 104 $A:auger_shaft[axis=x]"; do w "$k"; done; ./c.sh key 1 tap >/dev/null; sleep .5
rc 102.5 142.5 105; q "data get block 102 142 104" 300
w "item replace entity @s hotbar.1 with create:metal_girder"; ./c.sh key 2 tap >/dev/null; w "setblock 107 141 105 stone"; w "tp @s 105.5 141 107.5 180 10"; w "setblock 106 142 105 create:metal_girder[axis=y,x=false,z=true,top=false,bottom=false]"; w "setblock 106 143 105 stone"; sleep .6; q "execute if block 106 142 105 create:metal_girder[z=true]"; ./c.sh screenshot o0.png >/dev/null
# свёрла
for k in "setblock 104 145 101 $A:borehead_bearing[facing=north,axis_along_first=true]" "setblock 104 145 100 chest" "setblock 103 145 100 $A:rockcutting_wheel[facing=north,axis_along_first=true]" "setblock 105 145 100 $A:rockcutting_wheel[facing=north,axis_along_first=true]" "setblock 104 145 99 create:mechanical_drill[facing=north]" "setblock 104 146 100 $A:rockcutting_wheel[facing=north,axis_along_first=true]" "fill 104 145 98 104 145 98 oak_planks" "setblock 103 145 101 create:creative_motor[facing=east,rpm=p64]"; do w "$k"; done; sleep 5
echo "доски целы: $(q "execute if block 104 145 98 oak_planks")"; q "data get block 104 145 101" 200; w "clear @s"; w "tp @s 107 145 103 130 10"; sleep .6; ./c.sh screenshot o1.png >/dev/null;
q "ponder $A:levitite_blend" >/dev/null; q "physblock ponder $A:levitite_blend_bucket" >/dev/null; sleep 4; ./c.sh screenshot o2.png >/dev/null; sleep 5;  ./c.sh screenshot o3.png >/dev/null; ./c.sh key escape tap >/dev/null
grep -c panicked game.out; magick o0.png o1.png +append a_.png; magick o2.png o3.png +append b_.png; magick a_.png b_.png -append -resize 1700x p.png
