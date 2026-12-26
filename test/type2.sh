# Машинка: клавиша J = редстоун + алмаз, приёмник с той же частотой, нажатие сидя
P=${AERO_TMP:?рабочая папка}; cd $P
bash type1.sh >/dev/null
q(){ timeout 10 ./c.sh command "$1" | sed 's/.*"chat":\[\(.*\)\],"ok.*/\1/' | cut -c1-${2:-300}; }
rc(){ ./c.sh mouse right down >/dev/null; sleep .1; ./c.sh mouse right up >/dev/null; sleep .6; }
c(){ ./c.sh click-at $1 $2 >/dev/null; sleep .3; }
c 235 246; c 175 312; c 225 197; ./c.sh screenshot t1.png >/dev/null; c 193 312; c 243 197; ./c.sh screenshot t2.png >/dev/null
c 287 197; c 333 300; sleep .6; echo "клавиши: $(q "data get block 104 141 103" 700)"
# приёмник: щелчок предметами по окошкам
q "tp @s 106.5 141 104.8 180 60" >/dev/null; sleep .5
./c.sh key 2 tap >/dev/null; sleep .2; ./c.sh look-at 106.5 141.2 103.66 >/dev/null; sleep .3; rc; ./c.sh key 3 tap >/dev/null; sleep .2; ./c.sh look-at 106.5 141.2 103.35 >/dev/null; sleep .3; rc
echo "приёмник: $(q "data get block 106 141 103" 500)"; ./c.sh screenshot t3.png >/dev/null
q "tp @s 104.5 141 105.5 180 30" >/dev/null; sleep .4; ./c.sh key 1 tap >/dev/null; ./c.sh look-at 104.5 141.2 103.5 >/dev/null; sleep .3; rc
./c.sh key j down >/dev/null; sleep .6; ./c.sh screenshot t4.png >/dev/null; echo "нажата, провод 15: $(q "execute if block 106 141 102 redstone_wire[power=15]")"; ./c.sh key j up >/dev/null; sleep .4; echo "отпущена, провод 0: $(q "execute if block 106 141 102 redstone_wire[power=0]")"
./c.sh key w down >/dev/null; sleep .4; ./c.sh key w up >/dev/null; echo "стоит: $(q "data get entity @s Pos")"
u(){ q "data get block 104 141 103 CurrentUser" 120; }; echo "сидит: $(u)"; ./c.sh key escape tap >/dev/null; sleep .6; echo "после Esc: $(u) $(./c.sh ui | grep -o '"screen":"[^"]*"')"
./c.sh key w down >/dev/null; sleep .3; ./c.sh key w up >/dev/null; echo "снова ходит: $(q "data get entity @s Pos")"
# Копирование: машинка в руке, щелчок по приёмнику, клавиша K
q "tp @s 106.5 141 104.8 180 60" >/dev/null; sleep .4; ./c.sh key 4 tap >/dev/null; ./c.sh look-at 106.75 141.2 103.8 >/dev/null; sleep .3; ./c.sh mouse right down >/dev/null; sleep .1; ./c.sh mouse right up >/dev/null; sleep .4; ./c.sh screenshot t5.png >/dev/null; ./c.sh key k tap >/dev/null; sleep .5; echo "предмет: $(q "data get entity @s SelectedItem" 600)"
grep -c panicked game.out; magick t1.png t2.png +append a_.png; magick t4.png t5.png +append b_.png; magick a_.png b_.png -append -resize 1800x t.png
