# Левитит в чаше, промывка и механический верстак (вантузомёт)
P=${AERO_TMP:?рабочая папка}; cd $P; A=physblock_aeronautics
q(){ timeout 10 ./c.sh command "$1" | sed 's/.*"chat":\[\(.*\)\],"ok.*/\1/' | cut -c1-${2:-300}; }
sum(){ q "summon item $1 {Item:{id:\"$2\",count:$3}}" >/dev/null; }
q "item replace entity @s hotbar.0 with water_bucket" >/dev/null; ./c.sh key 1 tap >/dev/null; q "tp @s 100.5 141 107 180 20" >/dev/null; sleep .4; ./c.sh look-at 100.5 141.6 105 >/dev/null; sleep .4; ./c.sh mouse right down >/dev/null; sleep .1; ./c.sh mouse right up >/dev/null; sleep .5; echo "вода: $(q "data get block 100 141 104" 400)"
sum "100.5 142.2 104.5" $A:end_stone_powder 4; sum "100.5 142.2 104.5" create:zinc_nugget 2
# промывка: вентилятор через воду
for k in "setblock 104 141 99 create:encased_fan[facing=east]" "setblock 103 141 99 create:creative_motor[facing=east,rpm=p128]" "fill 105 140 98 109 140 100 stone" "setblock 105 141 98 glass" "setblock 105 141 100 glass" "setblock 105 141 99 water" "setblock 106 141 98 glass" "setblock 106 141 100 glass"  "setblock 107 141 99 create:depot"; do r=$(q "$k"); case "$r" in *Неизв*|*жидал*|*еверн*) echo "!! $k $r";; esac; done
sum "107.5 142 99.5" $A:red_envelope 2
# дробление
for k in "setblock 109 143 103 create:crushing_wheel[axis=z]" "setblock 111 143 103 create:crushing_wheel[axis=z]" "setblock 109 143 104 create:creative_motor[facing=north,rpm=p64]" "setblock 111 143 104 create:creative_motor[facing=north,rpm=n64]"; do r=$(q "$k"); case "$r" in *Неизв*|*жидал*|*еверн*) echo "!! $k $r";; esac; done
sleep 1; sum "110.5 145 103.5" end_stone 1; sleep 14
echo "чаша: $(q "data get block 100 141 104" 600)"; echo "депо: $(q "data get block 107 141 99 Items")"; q "execute as @e[type=item] run data get entity @s Item" 500; q "tp @s 105.5 144 111 180 25" >/dev/null; sleep .5; ./c.sh screenshot m1.png >/dev/null; grep -c panicked game.out
