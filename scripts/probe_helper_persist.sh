#!/bin/sh
# Does the helper DEX keep serving after a client disconnects? Start it detached, connect/ping twice.
S="$1"
NAME=agent_galaxy_helper_persist
DEX=/data/local/tmp/agent-android-helper.dex
adb -s "$S" shell "ls -l $DEX" || exit 1
adb -s "$S" shell "setsid nohup sh -c 'CLASSPATH=$DEX app_process / dev.agentandroid.helper.AgentHelper --socket $NAME' >/dev/null 2>&1 &"
sleep 1.5
PORT=$(adb -s "$S" forward tcp:0 localabstract:$NAME)
echo "port=$PORT"
for i in 1 2 3; do
  python3 -c "
import socket,time
t=time.time(); s=socket.create_connection(('127.0.0.1',$PORT),timeout=3); s.sendall(b'ping\n'); print('conn $i', s.recv(200)[:80], f'{time.time()-t:.3f}s'); s.close()"
done
adb -s "$S" shell "ps -A | grep app_process | head -3"
