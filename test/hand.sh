# Воронка кладёт уголь в двигатель; раствор левитита ведром и огнивом
P=${AERO_TMP:?рабочая папка}; cd $P; A=physblock_aeronautics
q(){ timeout 10 ./c.sh command "$1" | sed 's/.*"chat":\[\(.*\)\],"ok.*/\1/' | cut -c1-${2:-300}; }
w(){ r=$(q "$1"); case "$r" in *Неизв*|*жидал*|*еверн*|*"е удал"*) echo "!! $1 $r";; esac; }
rc(){ ./c.sh look-at $1 $2 $3 >/dev/null; sleep .4; ./c.sh mouse right down >/dev/null; sleep .1; ./c.sh mouse right up >/dev/null; sleep .6; }
for k in "gamemode survival @s" "physblock purge" "fill 97 141 97 111 155 111 air" "kill @e[type=item]" "clear @s" "tp @s 104.5 141 108.5 180 10" "setblock 107 141 105 $A:red_portable_engine[facing=north]" "setblock 107 142 105 hopper[facing=down]{Items:[{Slot:0b,id:\"minecraft:coal\",count:3}]}" "setblock 104 140 105 stone" "item replace entity @s hotbar.0 with $A:levitite_blend_bucket" "item replace entity @s hotbar.1 with flint_and_steel"; do w "$k"; done; ./c.sh key 1 tap >/dev/null; sleep .5
rc 104.5 141.0 105.5; q "execute if block 104 141 105 $A:levitite_blend"; q "data get entity @s Inventory" 250; ./c.sh key 2 tap >/dev/null; rc 104.5 141.5 105.5; sleep 8
echo "левитит: $(q "execute if block 104 141 105 $A:levitite")"; q "data get block 107 141 105" 400; q "data get block 107 142 105 Items"; ./c.sh screenshot h.png >/dev/null; q "gamemode creative @s" >/dev/null; grep -c panicked game.out
