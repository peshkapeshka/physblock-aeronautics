# Случаи стыковки у земли; журнал trace.log. Для каждого: удары и наибольший скачок позы за тик после сцепки
P=${AERO_TMP:?рабочая папка}; cd $P; A=physblock_aeronautics
q(){ timeout 10 ./c.sh command "$1" >/dev/null; }
clean(){ q "physblock purge"; q "fill 90 141 90 118 160 118 air"; q "kill @e[type=item]"; : > trace.log; }
sum(){ awk -v n="$1" '/hit/{h++; if(!f)f=$1; l=$1; split($NF,v,"="); if(v[2]>m)m=v[2]; if(v[2]>=2)b++} /pose/{if(!s)s=$1; e=$1; if($1-s>60&&x[$3]!=""){split(x[$3],o," "); d=0; for(i=4;i<=9;i++){t=$i-o[i-3]; d+=t*t}; d=sqrt(d); if(d>j)j=d; if(d>0.002)c++}; x[$3]=$4" "$5" "$6" "$7" "$8" "$9} END{printf "%-10s тиков %d, ударов %d (с крошкой %d, тики %d..%d, сильнейший %.2f м/с); после сцепки скачок %.5f, тиков с дрожью %d\n",n,e-s,h,b,f?f-s:0,l?l-s:0,m,j,c}' trace.log; cp trace.log trace_$1.log; }
q "gamemode creative @s"; q "tp @s 112.5 143.5 104.5 90 0"; clean
D="$A:docking_connector"
ground(){ q "setblock 104 141 104 $D[facing=up]"; q "setblock 103 141 104 redstone_block"; }
hull(){ q "fill 101 146 101 107 146 107 iron_block"; q "fill 106 147 101 107 148 103 iron_block"; q "setblock 104 145 104 $D[facing=down]"; q "setblock 103 145 104 redstone_block"; }
ground; hull; sleep 1; q "physblock assemble 101 144 101 107 148 107"; sleep 7; sum top
q "tp @s 104.5 149 104.5"; : > trace.log; for i in 1 2 3; do q "physblock push 3 6 2"; sleep 1.2; done; sum push; q "tp @s 112.5 143.5 104.5 90 0"
clean; ground; hull; sleep 1; q "physblock gravity 0"; q "physblock assemble 101 144 101 107 148 107"; sleep 5; sum zero; q "physblock gravity 11"; 
# сбоку, корпус лежит на земле, разъёмы вровень
clean; q "setblock 100 141 104 $D[facing=east]"; q "setblock 100 142 104 redstone_block"; q "fill 104 141 102 108 142 106 iron_block"; q "setblock 103 141 104 $D[facing=west]"; q "setblock 103 142 104 redstone_block"; sleep 1; q "physblock assemble 103 141 102 108 142 106"; sleep 7; sum side
# корпус вплотную к столбу у земли
clean; ground; hull; q "fill 100 141 101 100 146 107 stone"; q "fill 108 141 101 108 146 107 stone"; sleep 1; q "physblock assemble 101 144 101 107 148 107"; sleep 7; sum walls
# две постройки: нижняя лежит на земле, верхняя висит на ней; затем расстыковка у земли
clean; q "fill 102 141 102 106 141 106 iron_block"; q "setblock 104 142 104 $D[facing=up]"; q "setblock 103 142 104 redstone_block"; q "fill 101 147 101 107 147 107 iron_block"; q "setblock 104 146 104 $D[facing=down]"; q "setblock 103 146 104 redstone_block"; sleep 1; q "physblock assemble 102 141 102 106 142 106"; q "physblock assemble 101 146 101 107 147 107"; sleep 7; sum ships
clean; ground; hull; sleep 1; q "physblock assemble 101 144 101 107 148 107"; sleep 4; : > trace.log; q "setblock 103 141 104 air"; sleep 3; sum release; tail -1 trace_release.log; ./c.sh screenshot $P/rel.png >/dev/null; grep -c panicked game.out
