# Отказ сборки: тело не должно остаться второй копией, вещи — остаться в бочке
P=${AERO_TMP:?рабочая папка}; cd $P
q(){ timeout 10 ./c.sh command "$1" | grep -oE '"chat":.*' | cut -c1-${2:-260}; }
A=physblock_aeronautics
q "tp @s 108.5 143 104.5 60 20" >/dev/null; sleep 1
q "physblock purge" >/dev/null; q "fill 97 141 97 118 155 111 air" >/dev/null
q "setblock 104 143 108 $A:borehead_bearing[facing=north,axis_along_first=true]" >/dev/null
q "setblock 104 143 107 minecraft:barrel[facing=up]{Items:[{Slot:0b,id:\"minecraft:diamond\",count:5}]}" >/dev/null
q "item replace entity @s armor.head with create:goggles" >/dev/null
q "setblock 103 143 108 create:creative_motor[facing=east,rpm=p128]" >/dev/null
for i in 1 2 3 4; do sleep .7; ./c.sh command "physblock info" >/dev/null; done
q "data get block 104 143 107 Items"; ./c.sh look-at 104.5 143.5 108.3 >/dev/null; sleep .4; ./c.sh screenshot $P/x.png >/dev/null
