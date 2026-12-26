# 29: в Крае постройка падает в пустоту и всплывает у −40
P=${AERO_TMP:?рабочая папка}; cd $P; A=physblock_aeronautics; q(){ timeout 10 ./c.sh command "$1" | sed 's/.*"chat":\[\(.*\)\],"ok.*/\1/' | cut -c1-${2:-300}; }
q "physblock purge" >/dev/null; q "gamemode creative @s" >/dev/null; q "execute in minecraft:the_end run tp @s 204.5 11 204.5 180 70" >/dev/null; sleep 3
for k in "fill 200 10 200 209 10 209 glass" "fill 203 12 199 205 12 197 oak_planks" "physblock assemble 203 12 197 205 12 199"; do q "$k"; done
for i in 1 2 3 4 5 6 7 8; do sleep 1.2; q "physblock info" 400 | grep -oE 'центр[^\\"]*|\([0-9.-]+[^)]*\)' | head -2 | tr '\n' ' '; done; echo; q "physblock info" 500; ./c.sh screenshot e0.png >/dev/null
q "tp @s 204.5 -30 198.5 180 60" >/dev/null; sleep 2.5; ./c.sh screenshot e1.png >/dev/null
q "physblock purge" >/dev/null; q "fill 200 10 200 209 10 209 air" >/dev/null; q "execute in minecraft:overworld run tp @s 104.5 141 108.5 180 10" >/dev/null; sleep 2; echo "дост: $(q "execute if entity @s[advancements={$A:call_of_the_void=true}]")"; grep -c panicked game.out; magick e0.png e1.png +append -resize 1600x e.png
