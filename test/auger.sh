# Шнек: поток, обратное вращение, добыча буров, кожух
P=${AERO_TMP:?рабочая папка}; cd $P; A=physblock_aeronautics
q(){ timeout 10 ./c.sh command "$1" | sed 's/.*"chat":\[\(.*\)\],"ok.*/\1/' | cut -c1-${2:-300}; }
s(){ q "setblock $1" >/dev/null; }
for k in "weather clear" "time set day" "physblock purge" "gamemode creative @s" "clear @s" "fill 97 141 97 118 155 111 air" "kill @e[type=item]" "tp @s 108.5 143 105.5 90 25" "item replace entity @s armor.head with create:goggles"; do q "$k" >/dev/null; done; sleep 1
s "104 143 103 barrel[facing=up]{Items:[{Slot:0b,id:\"minecraft:diamond\",count:40}]}"; s "104 142 106 hopper"; true
s "104 143 104 $A:auger_shaft[axis=z]"; s "104 143 105 $A:auger_shaft[axis=z]"; s "104 143 106 $A:auger_cog[axis=z]"
s "105 143 106 create:cogwheel[axis=z]"; s "105 143 107 create:creative_motor[facing=north,rpm=p128]"
sleep 2; ./c.sh look-at 104.5 143.5 105.5 >/dev/null; sleep .3; ./c.sh screenshot a1.png >/dev/null; sleep 5
echo "север: $(q "data get block 104 143 103 Items")"; echo "воронка юг: $(q "data get block 104 142 106 Items")"; echo "воронка север: $(q "data get block 104 142 104 Items")"
s "105 143 107 create:creative_motor[facing=north,rpm=n128]"; sleep 7
echo "обратно, север: $(q "data get block 104 143 103 Items")"; echo "воронка юг: $(q "data get block 104 142 106 Items")"; echo "воронка север: $(q "data get block 104 142 104 Items")"; echo "на земле: $(q "execute if entity @e[type=item]")"
for i in 4; do q "data get block 104 143 10$i" 420; done
# Кожух
q "item replace entity @s weapon.mainhand with create:industrial_iron_block 4" >/dev/null; ./c.sh interact 104 143 105 >/dev/null; sleep .5; echo "кожух: $(q "execute if block 104 143 105 $A:auger_shaft[encased=true]")"; ./c.sh screenshot a2.png >/dev/null
q "item replace entity @s weapon.mainhand with create:wrench" >/dev/null; ./c.sh interact 104 143 105 >/dev/null; sleep .5; echo "снят: $(q "execute if block 104 143 105 $A:auger_shaft[encased=false]")"
./c.sh interact 104 143 105 >/dev/null; sleep .5; echo "ключ → шестерня: $(q "execute if block 104 143 105 $A:auger_cog")"
# Бур, за ним линия шнеков: добыча идёт в шнек, не на землю
for k in "physblock purge" "fill 97 141 97 118 155 111 air" "kill @e[type=item]" "fill 104 143 102 104 143 102 stone"; do q "$k" >/dev/null; done
s "104 143 103 create:mechanical_drill[facing=north]"; s "104 143 104 $A:auger_shaft[axis=z]"; s "104 143 105 $A:auger_shaft[axis=z]"; s "104 143 106 $A:auger_cog[axis=z]"; s "104 142 106 hopper"
s "105 143 106 create:cogwheel[axis=z]"; s "105 143 107 create:creative_motor[facing=north,rpm=p256]"
for i in 1 2 3; do sleep 4; echo "камень: $(q "execute if block 104 143 102 stone")"; s "104 143 102 stone"; done; sleep 3
echo "воронка: $(q "data get block 104 142 106 Items")"; echo "шнек у бура: $(q "data get block 104 143 104" 420)"; echo "на земле: $(q "execute if entity @e[type=item]")"; ./c.sh screenshot a2.png >/dev/null
grep -c panicked game.out; magick a1.png a2.png +append -resize 1800x a.png
