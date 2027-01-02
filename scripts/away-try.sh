#!/bin/bash
# Tries whether a phone finds the computer at home from a mobile network. All of it is on this one machine, in
# networks that lead nowhere else: a home with a router, as real ones have it, and a provider of mobile networks
# that lets nobody in. It takes an administrator, so it is for a machine that nobody uses, such as one at GitHub.
# $1: the program "away" of the examples. $2: how the router is asked, "pcp" or "upnp", or "meet" if it lets nobody ask,
# and the two have to meet halfway.
set -euo pipefail
exe=$(realpath "$1") how=${2:-upnp}
top=$(mktemp -d)
at() { local n=$1; shift; ip netns exec "$n" "$@"; }
end() {
    exec 8>&- 9>&- 2> /dev/null || true
    kill $(jobs -p) 2> /dev/null || true
    for n in home router mobile phone net; do ip netns del "$n" 2> /dev/null || true; done
}
trap end EXIT
for n in home router mobile phone net; do ip netns add $n; at $n ip link set lo up; done

# wire A B: a wire between two of them, called after the other end.
wire() { ip link add "$2" netns "$1" type veth peer name "$1" netns "$2"; at "$1" ip link set "$2" up; at "$2" ip link set "$1" up; }
# With an address of its own, as it would take another one whenever a wire is pulled out.
bridge() { at "$1" ip link add lan address "$2" type bridge; at "$1" ip link set lan up; }
plug() { at "$1" ip link set "$2" master lan; }

# The internet is a switch.
bridge net 02:00:00:00:00:01
wire net router; plug net router; at router ip addr add 11.0.0.1/24 dev net
wire net mobile; plug net mobile; at mobile ip addr add 11.0.0.2/24 dev net
# At home the router has a switch.
bridge router 02:00:00:00:00:02; at router ip addr add 192.168.7.1/24 dev lan
wire router home; plug router home; at home ip addr add 192.168.7.2/24 dev router; at home ip route add default via 192.168.7.1
at_home() { wire router phone; plug router phone; at phone ip addr add 192.168.7.3/24 dev router; at phone ip route add default via 192.168.7.1; }
elsewhere() { wire mobile phone; at mobile ip addr add 10.9.0.1/24 dev phone; at phone ip addr add 10.9.0.2/24 dev mobile; at phone ip route add default via 10.9.0.1; }
# Both give one address to all behind them, and let nobody in who was not called.
for n in router mobile; do
    at $n sysctl -qw net.ipv4.ip_forward=1
    at $n iptables-legacy -t nat -A POSTROUTING -o net -j MASQUERADE
    at $n iptables-legacy -P FORWARD DROP
    # They have nothing to say to strangers either. If they took such a packet, it would hold the port that is needed for the way out.
    at $n iptables-legacy -A INPUT -i net -m conntrack --ctstate NEW -j DROP
    at $n iptables-legacy -A FORWARD -m conntrack --ctstate ESTABLISHED,RELATED -j ACCEPT
    at $n iptables-legacy -A FORWARD -i net -j DROP
    at $n iptables-legacy -A FORWARD -j ACCEPT
done
# What miniupnpd puts its ways into (it knows only the older tables), before what lets nobody in.
at router iptables-legacy -t nat -N MINIUPNPD; at router iptables-legacy -t nat -N MINIUPNPD-POSTROUTING; at router iptables-legacy -N MINIUPNPD
at router iptables-legacy -t nat -A PREROUTING -i net -j MINIUPNPD; at router iptables-legacy -I FORWARD 1 -i net -j MINIUPNPD
cat > "$top/router.conf" << END
ext_ifname=net
listening_ip=lan
http_port=5555
enable_upnp=$([ "$how" = upnp ] && echo yes || echo no)
enable_pcp_pmp=$([ "$how" = pcp ] && echo yes || echo no)
secure_mode=yes
uuid=8d4f5c86-5d0a-4b4c-9d5b-0a4b6a0c7e11
allow 1024-65535 192.168.7.0/24 1024-65535
deny 0-65535 0.0.0.0/0 0-65535
END
at router ip route add 239.0.0.0/8 dev lan
[ "$how" = meet ] || at router miniupnpd -d -f "$top/router.conf" -P "$top/router.pid" > "$top/router.log" 2>&1 &
sleep 1

says() { tail -n 60 "$top"/*.log | tail -n 200; }
until_() {
    local file=$1 what=$2 end=$((SECONDS + 130))
    until grep -qs "$what" "$file"; do
        if [ $SECONDS -gt $end ] || grep -qs "not in time" "$file".log; then says; echo "NOT: $what"; exit 1; fi
        sleep 0.1
    done
    grep "$what" "$file" | tail -1
}
export RUST_LOG=wunoo_core=debug
# The board, in the internet. Each address has one voice.
ips=; for n in $(seq 21 29); do at net ip addr add 11.0.0.$n/24 dev lan; ips+=,11.0.0.$n; done
at net "$exe" board "${ips#,}" > "$top/board" 2> "$top/board.log" &
sleep 1; export WUNOO_BOARD; WUNOO_BOARD=$(head -1 "$top/board"); echo "board: $WUNOO_BOARD"
mkfifo "$top/to-home" "$top/to-phone"
at_home
at home "$exe" home "$top/h" < "$top/to-home" > "$top/home" 2> "$top/home.log" &
exec 8> "$top/to-home"
until_ "$top/home" "^ok: there is a way in"
grep "^door" "$top/home"
until_ "$top/home" "^link"
link=$(sed -n 's/^link: //p' "$top/home")
at phone "$exe" phone "$top/p" "$link" < "$top/to-phone" > "$top/phone" 2> "$top/phone.log" &
exec 9> "$top/to-phone"
until_ "$top/phone" "^ok: paired"
sleep 2

echo "-- it leaves the house"
at phone ip link del router
elsewhere
echo away >&9
until_ "$top/phone" "^ok: connected, away"
until_ "$top/phone" "^ok: sent"
cmp "$top/p/0 away.bin" "$top/h/gets/0 away.bin" && echo "ok: it is there, and whole"

echo "-- somebody tries the door"
[ "$how" = meet ] && door=47474 || door=$(sed -n 's/^door: .*:\([0-9]*\)$/\1/p' "$top/home" | tail -1)
at mobile python3 - 11.0.0.1 "$door" << 'END'
# The first packet of a stranger, as QUIC has it, made with the keys that everybody knows. And some nonsense.
import os, socket, sys
s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM); s.settimeout(3); s.connect((sys.argv[1], int(sys.argv[2])))
for p in [os.urandom(1200), b"\xc0\0\0\0\1\x08" + os.urandom(8) + b"\0\0\x44\x9e" + os.urandom(1182), b"\xca\x1a\x2a\x3a\x4a\x08" + os.urandom(8) + b"\0" + os.urandom(1185), b"hello"]:
    s.send(p)
    try: print("NOT: it said", len(s.recv(2000)), "bytes to", p[:6].hex()); sys.exit(1)
    except TimeoutError: pass
print("ok: silence")
END

echo "-- and comes home"
at phone ip link del mobile
at_home
echo here >&9
until_ "$top/phone" "^ok: connected, here"
until_ "$top/h/gets/1 here.bin" "" > /dev/null; sleep 1
cmp "$top/p/1 here.bin" "$top/h/gets/1 here.bin" && echo "ok: it is there, and whole"

echo "-- Wunoo ends, and the door is closed"
exec 9>&-; exec 8>&-
for _ in $(seq 50); do at router iptables-legacy -t nat -S MINIUPNPD | grep -q DNAT || break; sleep 0.1; done
if at router iptables-legacy -t nat -S MINIUPNPD | grep DNAT; then echo "NOT: it is still open"; exit 1; fi
echo "ok: closed"
