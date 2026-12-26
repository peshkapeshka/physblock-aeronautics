# Стыковка: жидкость и два тела; оставляет состыкованными для перезахода (dock3.sh)
P=${AERO_TMP:?рабочая папка}; cd $P; A=physblock_aeronautics
q(){ timeout 10 ./c.sh command "$1" | sed 's/.*"chat":\[\(.*\)\],"ok.*/\1/' | cut -c1-${2:-300}; }
s(){ q "setblock $1" >/dev/null; }
shot(){ ./c.sh screenshot $P/$1.png >/dev/null; }
other(){ q "data get block $1 OtherConnector" | grep -oE 'I; [-0-9, ]+' | tr -d 'I;,' ; }
for k in "weather clear" "time set day" "physblock purge" "fill 97 141 97 118 155 111 air" "fill 97 140 97 111 140 111 stone" "kill @e[type=item]" "tp @s 109.5 142.5 105.5 90 10"; do q "$k" >/dev/null; done; sleep 1
# слева: земля с насосом; справа: два тела
s "104 141 108 $A:docking_connector[facing=up]"; s "103 141 108 redstone_block"; s "104 141 110 create:fluid_tank{PbFluid:{Fluid:\"minecraft:water\",Amount:8000}}"; s "104 141 109 create:mechanical_pump[facing=north]"; s "105 141 109 create:cogwheel[axis=z]"; s "105 141 110 create:creative_motor[facing=north,rpm=p64]"
s "104 145 108 $A:docking_connector[facing=down]"; s "103 145 108 redstone_block"; s "105 145 108 iron_block"
s "104 141 103 $A:docking_connector[facing=up]"; s "103 141 103 redstone_block"; s "105 141 103 iron_block"; s "104 145 103 $A:docking_connector[facing=down]"; s "103 145 103 redstone_block"; s "105 145 103 iron_block"
sleep 1.2; q "physblock assemble 103 141 103 105 141 103"; sleep .5; q "physblock assemble 103 145 103 105 145 103"; q "physblock assemble 103 145 108 105 145 108"; sleep 4
shot e1; sleep .5; shot e2; sleep .5; shot e3
echo "земля: $(q "data get block 104 141 108" 400)"; o=$(other "104 141 108"); echo "на теле ($o): $(q "data get block $o" 500)"
q "data get block 104 141 110 PbFluid" ; grep -c panicked game.out
for p in "e1 e2" "e2 e3"; do set -- $p; echo "разница кадров: $(magick $1.png $2.png -crop 940x500+0+230 -metric AE -fuzz 6% -compare -format '%[distortion]' info:)"; done
