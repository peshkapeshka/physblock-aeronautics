# Кнопки окна схемы: по снимку до и после каждой
P=${AERO_TMP:?рабочая папка}; cd $P; A=physblock_aeronautics
q(){ timeout 10 ./c.sh command "$1" >/dev/null; }
at(){ ./c.sh look-at $1 $2 $3 >/dev/null; sleep .3; }
for k in "physblock purge" "gamemode creative @s" "clear @s" "fill 97 141 97 118 155 111 air" "tp @s 104.5 141 105.5 180 10" "fill 102 141 100 107 141 103 oak_planks" "fill 103 142 101 105 144 101 oak_planks" "item replace entity @s hotbar.0 with $A:contraption_diagram 9"; do q "$k"; done; ./c.sh key 1 tap >/dev/null; sleep .5
at 104.5 143.5 102; ./c.sh mouse right down >/dev/null; sleep .1; ./c.sh mouse right up >/dev/null; q "physblock assemble 102 141 100 107 144 103"; ./c.sh key 5 tap >/dev/null; sleep 1.5
[ -n "$1" ] && { q "tp @s 104.5 142 102.8 180 0"; sleep .6; }
at 104.5 143.5 102; ./c.sh mouse right down >/dev/null; sleep .1; ./c.sh mouse right up >/dev/null; sleep 1.2; ./c.sh screenshot $P/s0.png >/dev/null; ./c.sh ui | cut -c1-600
S=$(./c.sh ui | grep -o '"gui_size":\[[^]]*' | tr -d 'a-z"_:['); X=$(echo $S | awk -F, '{print int($1/2)-128}'); Y=$(echo $S | awk -F, '{print int($2/2)-96}'); echo "лист $X $Y"
i=1; for b in "17 17" "17 37" "17 57" "239 11" "231 18" "246 18" "239 25" "-60 26"; do set -- $b; ./c.sh click-at $((X+$1)) $((Y+$2)) >/dev/null; sleep .7; ./c.sh screenshot $P/s$i.png >/dev/null; i=$((i+1)); done
magick montage s[0-8].png -tile 3x3 -geometry 620x+4+4 s.png; ./c.sh key escape tap >/dev/null
