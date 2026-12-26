# Левитит: вода, 4 порошка и 2 цинка в горячей чаше, затем ведром из чаши
P=${AERO_TMP:?рабочая папка}; cd $P; A=physblock_aeronautics
q(){ timeout 10 ./c.sh command "$1" | sed 's/.*"chat":\[\(.*\)\],"ok.*/\1/' | cut -c1-${2:-300}; }
rc(){ ./c.sh look-at $1 $2 $3 >/dev/null; sleep .4; ./c.sh mouse right down >/dev/null; sleep .1; ./c.sh mouse right up >/dev/null; sleep .5; }
for k in "setblock 100 140 105 stone" "setblock 100 141 105 stone" "kill @e[type=item]" "fill 99 143 104 100 143 104 air" "setblock 100 141 104 air" "setblock 100 141 104 create:basin" "clear @s" "item replace entity @s hotbar.0 with water_bucket" "item replace entity @s hotbar.1 with bucket" "gamemode survival @s" "tp @s 100.5 142 105.6 180 60"; do q "$k" >/dev/null; done; ./c.sh key 1 tap >/dev/null
rc 100.5 141.3 104.5; echo "вода: $(q "data get block 100 141 104" 700 | grep -o 'PbBasinShow.*')"
q "gamemode creative @s" >/dev/null; q "tp @s 101.5 141 107.5 160 20" >/dev/null
q "fill 100 140 105 100 141 105 air" >/dev/null; q "setblock 100 139 105 stone" >/dev/null; q "setblock 100 140 104 create:blaze_burner[blaze=smouldering]" >/dev/null; q "item replace entity @s hotbar.0 with create:creative_blaze_cake" >/dev/null; q "tp @s 100.5 141 107 180 30" >/dev/null; sleep .4; rc 100.5 140.5 105.0; echo "горелка: $(q "data get block 100 140 104") $(q "execute if block 100 140 104 create:blaze_burner[blaze=kindled]") $(q "execute if block 100 140 104 create:blaze_burner[blaze=seething]")"
q "summon item 100.5 142.2 104.5 {Item:{id:\"$A:end_stone_powder\",count:4},Motion:[0.0,-0.3,0.0]}" >/dev/null; sleep 1.5; q "summon item 100.5 142.2 104.5 {Item:{id:\"create:zinc_nugget\",count:2}}" >/dev/null; sleep 1.5
echo "сложено: $(q "data get block 100 141 104" 900 | grep -o 'PbBasinShow.*')"
q "setblock 100 143 104 create:mechanical_mixer" >/dev/null; q "setblock 99 143 104 create:cogwheel[axis=y]" >/dev/null; q "setblock 99 144 104 create:creative_motor[facing=down,rpm=p128]" >/dev/null; sleep 12
echo "итог: $(q "data get block 100 141 104" 900 | grep -o 'PbBasinShow.*')"; q "execute as @e[type=item] run data get entity @s Item"
./c.sh screenshot l0.png >/dev/null
q "fill 99 143 104 100 144 104 air" >/dev/null; q "fill 100 140 105 100 141 105 stone" >/dev/null; q "gamemode survival @s" >/dev/null; q "tp @s 100.5 142 105.6 180 60" >/dev/null; ./c.sh key 2 tap >/dev/null; sleep .3; rc 100.5 141.3 104.5; q "data get entity @s Inventory" 300; q "gamemode creative @s" >/dev/null; grep -c panicked game.out
