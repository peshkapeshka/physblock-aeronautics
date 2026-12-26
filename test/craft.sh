# Картофельная пушка на механических верстаках 4×3; $1 — «вправо» для зрителя
P=${AERO_TMP:?рабочая папка}; cd $P; A=physblock_aeronautics; R=${1:-right}
q(){ timeout 10 ./c.sh command "$1" | sed 's/.*"chat":\[\(.*\)\],"ok.*/\1/' | cut -c1-${2:-300}; }
w(){ r=$(q "$1"); case "$r" in *Неизв*|*жидал*|*еверн*|*е\ удал*|*Нет*) echo "!! $1 $r";; esac; }
for k in "physblock purge" "fill 97 141 97 111 155 111 air" "kill @e[type=item]" "clear @s" "gamemode creative @s" "tp @s 104.5 142 100.5 0 0"; do w "$k"; done
row(){ y=$1; d=$2; x=106; shift 2; for i in "$@"; do w "setblock $x $y 105 create:mechanical_crafter[facing=north,pointing=$d]"; [ $i = - ] || w "item replace block $x $y 105 container.0 with $i"; x=$((x-1)); done; }
row 143 down create:copper_sheet redstone - -; row 142 $R minecraft:dried_kelp_block create:cogwheel create:fluid_pipe create:fluid_pipe; row 141 up create:copper_sheet redstone - -
w "setblock 107 142 105 create:cogwheel[axis=z]"; w "setblock 107 142 106 create:creative_motor[facing=north,rpm=p128]"; sleep 1; ./c.sh screenshot c0.png >/dev/null; q "data get block 105 142 105" 400
w "setblock 105 144 105 redstone_block"; sleep 9; ./c.sh screenshot c1.png >/dev/null; q "execute as @e[type=item] run data get entity @s Item"; grep -c panicked game.out; magick c0.png c1.png +append -resize 1700x p.png
