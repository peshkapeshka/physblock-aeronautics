# 33: пружина брошена с высоты 300, игрок остаётся в творческом
P=${AERO_TMP:?рабочая папка}; cd $P; A=physblock_aeronautics; q(){ timeout 10 ./c.sh command "$1" | sed 's/.*"chat":\[\(.*\)\],"ok.*/\1/' | cut -c1-300; }
for k in "kill @e[type=item]" "clear @s" "setblock 104 300 109 stone" "tp @s 104.5 301 109.5 180 30" "item replace entity @s hotbar.4 with $A:spring 2"; do q "$k" >/dev/null; done; ./c.sh key 5 tap >/dev/null; sleep 1; ./c.sh key q tap >/dev/null; sleep 9
echo "дост: $(q "execute if entity @s[advancements={$A:must_come_up=true}]")"; q "execute as @e[type=item] run data get entity @s Pos"; q "tp @s 104.5 141 108.5 180 10" >/dev/null; q "setblock 104 300 109 air" >/dev/null
