set -x
root=$PWD; mkdir -p out; cd out
bin=$root/target/release
swiftc -o ui $root/probe/ui.swift || exit 1
sw_vers; system_profiler SPDisplaysDataType
shot() { screencapture -x "$1.png" "$1-second.png"; ./ui windows $game | tr -d '\n '; echo; }
old() { screencapture -x "$1.png"; ./ui windows $game; }
key() { ./ui key "$@"; }
$bin/isotope-server --listen 127.0.0.1:27020 2>server.log & sleep 1
$bin/isotope-game --connect 127.0.0.1:27020 2>game1.log & other=$!
for _ in $(seq 40); do grep -q "map ready" game1.log && break; sleep .5; done
$bin/isotope-game --connect 127.0.0.1:27020 2>game2.log & game=$!
for _ in $(seq 40); do grep -q "map ready" game2.log && break; sleep .5; done
sleep 1; ./ui front $game; sleep 1; shot 01-start
./ui windows $game | tr -d '\n ' ; echo
read -r cx cy < <(./ui windows $game | tr -d '\n ' | sed -E 's/.*Height=([0-9.]+);Width=([0-9.]+);X=([0-9.]+);Y=([0-9.]+).*/\1 \2 \3 \4/' | awk '{print $3+$2/2, $4+$1/2}')
echo "center $cx $cy"
./ui click $cx $cy; sleep .5; shot 02-clicked; ./ui where
./ui move 40 0; sleep .3; shot 03-looked-right; ./ui where
key 13 1000; sleep .3; shot 04-walked
key 13 300 1048576; sleep .5; shot 05-command-w
key 53 50; sleep .3; shot 06-escape
key 3 50 1310720; sleep 3; shot 07-fullscreen; cat game2.log | tail -3
key 3 50 1310720; sleep 3; shot 08-window-again
clang -fobjc-arc -framework Cocoa -o vd $root/probe/vd.m
place() { osascript -e "tell application \"System Events\" to set position of window 1 of (first process whose unix id is $game) to {$1, $2}"; sleep 2; }
./vd > vd.txt & vd=$!; sleep 5; cat vd.txt
x=$(sed -E 's/.*x=([-0-9.]+).*/\1/' vd.txt); y=$(sed -E 's/.* y=([-0-9.]+).*/\1/' vd.txt)
place $((x + 100)) $((y + 60)); shot 09-2x
key 3 50 1310720; sleep 3; shot 10-2x-fullscreen
key 3 50 1310720; sleep 3
place 0 31; shot 11-1x-again
kill $vd; sleep 2
./ui click $cx $cy; sleep .3
open -a Finder; sleep 1; shot 12-other-program
./ui front $game; sleep 1; ./ui click $cx $cy; sleep .3
key 4 50 1048576; sleep 1; shot 13-hidden
./ui front $game; sleep 1; shot 14-shown
key 12 50 1048576; sleep 1.5; kill -0 $game && echo "STILL RUNNING after Command+Q"; tail -3 server.log
wait $game; echo "exit $?"
game=$other; ./ui quit $other; sleep 1.5; kill -0 $other && echo "STILL RUNNING after quit"; tail -3 server.log
wait $other; echo "exit $?"
cat game1.log game2.log server.log; ls logs
set +x
for f in *.png; do
  sips -s format jpeg -s formatOptions 60 "$f" --out "${f%.png}.jpg" >/dev/null; sips -g pixelWidth "$f" | tail -1
  echo "FILE ${f%.png}.jpg"; base64 -b 200 -i "${f%.png}.jpg"; echo "END FILE"
done
