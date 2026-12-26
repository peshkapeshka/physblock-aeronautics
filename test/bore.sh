#!/bin/bash
# Буровая голова: сборка, бурение стены, добыча в сундук, остановка рукой, ошибки. Написан в облаке, в игре не запускался
P=${AERO_TMP:?рабочая папка}; cd $P; A=physblock_aeronautics
q(){ timeout 10 ./c.sh command "$1" | sed 's/.*"chat":\[\(.*\)\],"ok.*/\1/' | cut -c1-${2:-300}; }
shot(){ ./c.sh screenshot $P/$1.png >/dev/null; }
s(){ q "setblock $1" >/dev/null; }
head(){ q "data get block 104 143 108" 500; }
base(){ for k in "time set day" "physblock purge" "gamemode creative @s" "clear @s" "fill 97 141 97 118 155 111 air" "kill @e[type=item]" "tp @s 108.5 143 109 60 5" "item replace entity @s armor.head with create:goggles"; do q "$k" >/dev/null; done; s "104 143 108 $A:borehead_bearing[facing=north,axis_along_first=true]"; }
go(){ s "103 143 108 create:creative_motor[facing=east,rpm=p128]"; sleep ${1:-2}; }
# Без колёс и без хранилища: голова не собирается и называет причину.
base; s "104 143 107 stone"; go; ./c.sh look-at 104.5 143.5 108.5 >/dev/null; sleep .5; shot b1; echo "без колёс (PbFault 1): $(head)"
base; s "104 143 107 $A:rockcutting_wheel[facing=north,axis_along_first=false]"; go; ./c.sh look-at 104.5 143.5 108.5 >/dev/null; sleep .5; shot b2; echo "без сундука (PbFault 2): $(head)"
# Три колеса на сундуке грызут камень и руду.
base; q "fill 100 140 101 108 147 105 stone" >/dev/null; s "104 143 105 diamond_ore"; s "104 143 107 chest"
for x in 103 105; do s "$x 143 107 $A:rockcutting_wheel[facing=north,axis_along_first=true]"; done; s "104 143 106 $A:rockcutting_wheel[facing=north,axis_along_first=true]"
go 3; shot b3; echo "крутится (PbWheels 3): $(head)"; q "physblock info" 600; sleep 20; shot b4
echo "стало воздухом: $(q "execute if blocks 103 142 104 105 144 105 103 150 104 all")"; echo "предметы на земле: $(q "execute if entity @e[type=item]")"
./c.sh interact 104 143 108 >/dev/null; sleep 5; shot b5; echo "после остановки (нули): $(head)"; echo "сундук: $(q "data get block 104 143 107 Items" 600)"
grep -c panicked game.out; magick b1.png b2.png +append a_.png; magick b3.png b4.png b5.png +append b_.png; magick a_.png b_.png -append -resize 1800x b.png
