# 6: полный сундук останавливает голову, после разгрузки она едет дальше
P=${AERO_TMP:?рабочая папка}; cd $P; A=physblock_aeronautics
q(){ timeout 10 ./c.sh command "$1" | sed 's/.*"chat":\[\(.*\)\],"ok.*/\1/' | cut -c1-${2:-300}; }
st(){ q "data get block 104 143 108" 600 | grep -oE 'Stalled: [01]b|RotationSpeed: [-0-9.]+|RecoveryTimer: [0-9]+' | tr '\n' ' '; echo; }
for k in "physblock purge" "fill 97 141 97 111 155 111 air" "kill @e[type=item]" "clear @s" "gamemode creative @s" "tp @s 108.5 143 109 60 5" "setblock 104 143 108 $A:borehead_bearing[facing=north,axis_along_first=true]" "fill 100 141 101 108 147 105 stone" "setblock 104 143 107 chest" "setblock 103 143 107 $A:rockcutting_wheel[facing=north,axis_along_first=true]" "setblock 105 143 107 $A:rockcutting_wheel[facing=north,axis_along_first=true]" "setblock 104 143 106 $A:rockcutting_wheel[facing=north,axis_along_first=true]"; do q "$k" >/dev/null; done
for i in $(seq 0 26); do q "item replace block 104 143 107 container.$i with dirt 64" >/dev/null; done
q "setblock 103 143 108 create:creative_motor[facing=east,rpm=p128]" >/dev/null; sleep 9; echo "полный: $(st)"
q "setblock 104 141 108 chest" >/dev/null; q "setblock 104 142 108 hopper[facing=down]" >/dev/null; for i in 1 2 3 4; do sleep 1.2; echo "разгрузка: $(st)"; done; q "data get block 104 141 108 Items" 200
sleep 25; q "data get block 104 141 108 Items" 400; ./c.sh screenshot f.png >/dev/null; grep -c panicked game.out
