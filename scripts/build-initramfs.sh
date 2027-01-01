#!/usr/bin/env sh
set -eu

ROOT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
TARGET=x86_64-unknown-linux-musl
INITRAMFS="$ROOT_DIR/build/initramfs"
OUTPUT="$ROOT_DIR/build/initramfs.cpio.gz"
SCENARIO=${HASARDOS_SCENARIO:-default}

cargo build \
    --manifest-path "$ROOT_DIR/Cargo.toml" \
    --release \
    --target "$TARGET" \
    --bins

mkdir -p "$INITRAMFS"
mkdir -p "$INITRAMFS/boot"
cat > "$INITRAMFS/boot/hasardos.bootstate" <<'EOF'
active = "a"
confirmed = true
attempts = 0
EOF
rm -f "$INITRAMFS/init"
cp "$ROOT_DIR/target/$TARGET/release/init" "$INITRAMFS/init"
strip --strip-all "$INITRAMFS/init"
chmod 0755 "$INITRAMFS/init"

mkdir -p "$INITRAMFS/bin" "$INITRAMFS/etc/hasardos/services"
mkdir -p "$INITRAMFS/run/hasardos"
rm -f "$INITRAMFS/etc/hasardos/services/"*.toml
rm -f "$INITRAMFS/etc/hasardos/watchdog.toml"
cp "$ROOT_DIR/target/$TARGET/release/service-test" "$INITRAMFS/bin/service-test"
strip --strip-all "$INITRAMFS/bin/service-test"
chmod 0755 "$INITRAMFS/bin/service-test"
cp "$ROOT_DIR/target/$TARGET/release/hasardos" "$INITRAMFS/bin/hasardos"
strip --strip-all "$INITRAMFS/bin/hasardos"
chmod 0755 "$INITRAMFS/bin/hasardos"

mkdir -p "$INITRAMFS/bin" "$INITRAMFS/usr/sbin" "$INITRAMFS/lib" "$INITRAMFS/lib64"
cp /usr/bin/busybox "$INITRAMFS/bin/busybox"
chmod 0755 "$INITRAMFS/bin/busybox"

mkdir -p "$INITRAMFS/sbin"
IPTABLES_REAL=/usr/sbin/xtables-legacy-multi
cp "$IPTABLES_REAL" "$INITRAMFS/sbin/iptables"
chmod 0755 "$INITRAMFS/sbin/iptables"
mkdir -p "$INITRAMFS/usr/lib"
if [ -d /usr/lib/x86_64-linux-gnu/xtables ]; then
    mkdir -p "$INITRAMFS/usr/lib/x86_64-linux-gnu"
    cp -a /usr/lib/x86_64-linux-gnu/xtables "$INITRAMFS/usr/lib/x86_64-linux-gnu/"
fi
if [ -f /lib64/ld-linux-x86-64.so.2 ]; then
    mkdir -p "$INITRAMFS/lib64"
    cp -L /lib64/ld-linux-x86-64.so.2 "$INITRAMFS/lib64/ld-linux-x86-64.so.2"
    chmod 0755 "$INITRAMFS/lib64/ld-linux-x86-64.so.2"
fi
ldd "$IPTABLES_REAL" 2>/dev/null | awk '/=>/{print $3} /^\//{print $1}' | sort -u | while read -r lib; do
    [ -n "$lib" ] || continue
    target="$INITRAMFS$lib"
    mkdir -p "$(dirname "$target")"
    cp -L "$lib" "$target"
done

mkdir -p "$INITRAMFS/usr/share/udhcpc"
cat > "$INITRAMFS/usr/share/udhcpc/default.script" <<'EOF'
#!/bin/sh
case "$1" in
    bound|renew)
        /bin/busybox ip addr add "$ip/$mask" dev "$interface"
        [ -n "${router:-}" ] && /bin/busybox ip route add default via "$router"
        : > /run/hasardos/dhcp.env
        printf 'ip=%s/%s\ninterface=%s\n' "$ip" "$mask" "$interface" > /run/hasardos/dhcp.env
        [ -n "${router:-}" ] && printf 'gateway=%s\n' "$router" >> /run/hasardos/dhcp.env
        : > /etc/resolv.conf
        for dns_server in $dns; do
            printf 'nameserver %s\n' "$dns_server" >> /etc/resolv.conf
        done
        ;;
    deconfig)
        /bin/busybox ip addr flush dev "$interface"
        ;;
esac
EOF
chmod 0755 "$INITRAMFS/usr/share/udhcpc/default.script"

case "$SCENARIO" in
default)
cat > "$INITRAMFS/etc/hasardos/services/test.toml" <<'EOF'
[service]
name = "welcome"
command = "/bin/service-test"
args = ["--demo-welcome"]
restart = "never"
backoff_ms = 250
EOF
cat > "$INITRAMFS/etc/hasardos/services/heartbeat.toml" <<'EOF'
[service]
name = "heartbeat"
command = "/bin/service-test"
args = ["--demo-heartbeat"]
restart = "never"
backoff_ms = 250

[wake.timer]
initial_ms = 1000
interval_ms = 2000
one_shot = false
EOF
;;
watchdog)
mkdir -p "$INITRAMFS/etc/hasardos"
cat > "$INITRAMFS/etc/hasardos/watchdog.toml" <<'EOF'
[watchdog]
enabled = true
timeout_seconds = 4
kick_interval_ms = 500
device = "/dev/watchdog0"
EOF
cat > "$INITRAMFS/etc/hasardos/services/watchdog-test.toml" <<'EOF'
[service]
name = "watchdog-test"
command = "/bin/service-test"
restart = "never"
backoff_ms = 100
EOF
;;
watchdog-starve)
mkdir -p "$INITRAMFS/etc/hasardos"
cat > "$INITRAMFS/etc/hasardos/watchdog.toml" <<'EOF'
[watchdog]
enabled = true
timeout_seconds = 2
kick_interval_ms = 100
device = "/dev/watchdog0"
test_starve_after_ms = 500
EOF
cat > "$INITRAMFS/etc/hasardos/services/watchdog-starve.toml" <<'EOF'
[service]
name = "watchdog-starve"
command = "/bin/service-test"
restart = "never"
backoff_ms = 100
EOF
;;
shutdown)
cat > "$INITRAMFS/etc/hasardos/services/shutdown-test.toml" <<'EOF'
[service]
name = "shutdown-test"
command = "/bin/service-test"
args = ["--signal-parent-term"]
restart = "never"
backoff_ms = 250
EOF
;;
orphan)
cat > "$INITRAMFS/etc/hasardos/services/orphan-test.toml" <<'EOF'
[service]
name = "orphan-test"
command = "/bin/service-test"
args = ["--spawn-orphan"]
restart = "never"
backoff_ms = 250
EOF
;;
delay)
cat > "$INITRAMFS/etc/hasardos/services/delay-test.toml" <<'EOF'
[service]
name = "delay-test"
command = "/bin/service-test"
args = ["--exit-after-ms", "100"]
restart = "on-failure"
backoff_ms = 200
EOF
;;
timer)
cat > "$INITRAMFS/etc/hasardos/services/timer-test.toml" <<'EOF'
[service]
name = "timer-test"
command = "/bin/service-test"
args = ["--exit-after-ms", "800"]
restart = "never"
backoff_ms = 100

[wake.timer]
initial_ms = 100
interval_ms = 300
one_shot = false
EOF
;;
escalate)
cat > "$INITRAMFS/etc/hasardos/services/escalate-test.toml" <<'EOF'
[service]
name = "escalate-test"
command = "/bin/service-test"
args = ["--ignore-term"]
restart = "never"
backoff_ms = 100
EOF
;;
socket)
cat > "$INITRAMFS/etc/hasardos/services/socket-test.toml" <<'EOF'
[service]
name = "socket-test"
command = "/bin/service-test"
args = ["--socket-wake"]
restart = "never"
backoff_ms = 100

[wake.socket]
path = "/run/hasardos/socket-test.sock"
type = "stream"
uid = 0
gid = 0
mode = "0660"
backlog = 16
fd = 3
EOF
cat > "$INITRAMFS/etc/hasardos/services/socket-client.toml" <<'EOF'
[service]
name = "socket-client"
command = "/bin/service-test"
args = ["--connect-socket", "/run/hasardos/socket-test.sock"]
restart = "never"
backoff_ms = 100
EOF
;;
cgroup)
cat > "$INITRAMFS/etc/hasardos/services/cgroup-test.toml" <<'EOF'
[service]
name = "cgroup-test"
command = "/bin/service-test"
args = ["--show-cgroup"]
restart = "never"
backoff_ms = 100

[limits]
memory_mb = 32
pids = 8
cpu_quota_us = 25000
cpu_period_us = 100000
EOF
;;
isolation)
cat > "$INITRAMFS/etc/hasardos/services/isolation-test.toml" <<'EOF'
[service]
name = "isolation-test"
command = "/bin/service-test"
args = ["--show-isolation"]
restart = "never"
backoff_ms = 100

[isolation]
pid = true
mount = true
uts = true
ipc = true
net = true
hostname = "hasardos-isolated"
EOF
;;
network)
cat > "$INITRAMFS/etc/hasardos/services/network-test.toml" <<'EOF'
[service]
name = "network-test"
command = "/bin/service-test"
args = ["--network-policy"]
restart = "never"
backoff_ms = 100

[network]
mode = "static"
interface = "eth0"
ipv4 = "10.42.0.10"
prefix = 8
gateway = "10.42.0.1"

[[network.ingress]]
protocol = "tcp"
port = 443
action = "allow"

[[network.egress]]
protocol = "tcp"
port = 53
action = "allow"
EOF
;;
dhcp)
cat > "$INITRAMFS/etc/hasardos/services/dhcp-test.toml" <<'EOF'
[service]
name = "dhcp-test"
command = "/bin/service-test"
args = ["--network-policy"]
restart = "never"
backoff_ms = 100

[network]
mode = "dhcp"
interface = "eth0"
dns = ["10.0.2.3"]

[[network.ingress]]
protocol = "tcp"
port = 443
action = "allow"

[[network.egress]]
protocol = "udp"
port = 53
action = "allow"
EOF
;;
storage)
cat > "$INITRAMFS/etc/hasardos/services/storage-test.toml" <<'EOF'
[service]
name = "storage-test"
command = "/bin/service-test"
args = ["--storage-write", "--storage-shutdown"]
restart = "never"
backoff_ms = 100

[storage]
data_device = "/dev/vda"
data_mount = "/data"
readonly = false
EOF
cat > "$INITRAMFS/etc/hasardos/services/storage-peer.toml" <<'EOF'
[service]
name = "storage-peer"
command = "/bin/service-test"
restart = "never"
backoff_ms = 100

[storage]
data_device = "/dev/vda"
data_mount = "/data"
readonly = false
EOF
;;
storage-read)
cat > "$INITRAMFS/etc/hasardos/services/storage-test.toml" <<'EOF'
[service]
name = "storage-test"
command = "/bin/service-test"
args = ["--storage-read", "--storage-shutdown"]
restart = "never"
backoff_ms = 100

[storage]
data_device = "/dev/vda"
data_mount = "/data"
readonly = false
EOF
;;
storage-conflict)
cat > "$INITRAMFS/etc/hasardos/services/storage-a.toml" <<'EOF'
[service]
name = "storage-a"
command = "/bin/service-test"
restart = "never"
backoff_ms = 100

[storage]
data_device = "/dev/vda"
data_mount = "/data"
readonly = false
EOF
cat > "$INITRAMFS/etc/hasardos/services/storage-b.toml" <<'EOF'
[service]
name = "storage-b"
command = "/bin/service-test"
restart = "never"
backoff_ms = 100

[storage]
data_device = "/dev/vdb"
data_mount = "/data"
readonly = false
EOF
;;
storage-log)
cat > "$INITRAMFS/etc/hasardos/services/storage-logger.toml" <<'EOF'
[service]
name = "storage-logger"
command = "/bin/service-test"
args = ["--storage-log"]
restart = "never"
backoff_ms = 100

[storage]
data_device = "/dev/vda"
data_mount = "/data"
readonly = false

[logging]
output = "file"
path = "/data/logs/storage-logger.log"
max_bytes = 4096
EOF
;;
storage-log-read)
cat > "$INITRAMFS/etc/hasardos/services/storage-logger.toml" <<'EOF'
[service]
name = "storage-logger"
command = "/bin/service-test"
args = ["--storage-log-read"]
restart = "never"
backoff_ms = 100

[storage]
data_device = "/dev/vda"
data_mount = "/data"
readonly = false
EOF
;;
logs)
cat > "$INITRAMFS/etc/hasardos/services/log-writer.toml" <<'EOF'
[service]
name = "log-writer"
command = "/bin/service-test"
args = ["--demo-heartbeat"]
restart = "never"
backoff_ms = 100

[wake.timer]
initial_ms = 100
interval_ms = 500
one_shot = false

[logging]
output = "file"
path = "/run/hasardos/logs/log-writer.log"
max_bytes = 128
EOF
cat > "$INITRAMFS/etc/hasardos/services/log-reader.toml" <<'EOF'
[service]
name = "log-reader"
command = "/bin/service-test"
args = ["--read-service-logs", "log-writer"]
restart = "never"
backoff_ms = 100
EOF
;;
traffic)
cat > "$INITRAMFS/etc/hasardos/services/tcp-server.toml" <<'EOF'
[service]
name = "tcp-server"
command = "/bin/service-test"
args = ["--tcp-server"]
restart = "never"
backoff_ms = 100

[network]
mode = "static"
interface = "eth0"
ipv4 = "10.42.0.20"
prefix = 24
gateway = "10.42.0.1"

[[network.ingress]]
protocol = "tcp"
port = 14443
action = "allow"
EOF
cat > "$INITRAMFS/etc/hasardos/services/udp-server.toml" <<'EOF'
[service]
name = "udp-server"
command = "/bin/service-test"
args = ["--udp-server"]
restart = "never"
backoff_ms = 100

[network]
mode = "static"
interface = "eth0"
ipv4 = "10.42.0.21"
prefix = 24
gateway = "10.42.0.1"

[[network.ingress]]
protocol = "udp"
port = 15353
action = "allow"
EOF
cat > "$INITRAMFS/etc/hasardos/services/denied-tcp.toml" <<'EOF'
[service]
name = "denied-tcp"
command = "/bin/service-test"
args = ["--tcp-client", "127.0.0.1"]
restart = "never"
backoff_ms = 100

[network]
mode = "disabled"
EOF
cat > "$INITRAMFS/etc/hasardos/services/tcp-client.toml" <<'EOF'
[service]
name = "tcp-client"
command = "/bin/service-test"
args = ["--tcp-client", "10.42.0.20"]
restart = "never"
backoff_ms = 100

[network]
mode = "static"
interface = "eth0"
ipv4 = "10.42.0.23"
prefix = 24
gateway = "10.42.0.1"

[[network.egress]]
protocol = "tcp"
port = 14443
action = "allow"
EOF
cat > "$INITRAMFS/etc/hasardos/services/udp-client.toml" <<'EOF'
[service]
name = "udp-client"
command = "/bin/service-test"
args = ["--udp-client", "10.42.0.21"]
restart = "never"
backoff_ms = 100

[network]
mode = "static"
interface = "eth0"
ipv4 = "10.42.0.22"
prefix = 24
gateway = "10.42.0.1"

[[network.egress]]
protocol = "udp"
port = 15353
action = "allow"
EOF
;;
seccomp)
cat > "$INITRAMFS/etc/hasardos/services/seccomp-ok.toml" <<'EOF'
[service]
name = "seccomp-ok"
command = "/bin/service-test"
args = ["--seccomp-ok"]
restart = "never"
backoff_ms = 100

[security]
seccomp = true
allow = ["getgroups"]
EOF
cat > "$INITRAMFS/etc/hasardos/services/seccomp-denied.toml" <<'EOF'
[service]
name = "seccomp-denied"
command = "/bin/service-test"
args = ["--seccomp-denial"]
restart = "never"
backoff_ms = 100

[security]
seccomp = true
allow = []
EOF
;;
abboot)
cat > "$INITRAMFS/etc/hasardos/services/test.toml" <<'EOF'
[service]
name = "service-test"
command = "/bin/service-test"
args = ["hello", "abboot"]
restart = "never"
backoff_ms = 100
EOF
cat > "$INITRAMFS/boot/hasardos.bootstate" <<'EOF'
active = "a"
attempted = "b"
confirmed = false
attempts = 1
EOF
;;
abrollback)
cat > "$INITRAMFS/etc/hasardos/services/test.toml" <<'EOF'
[service]
name = "service-test"
command = "/bin/service-test"
args = ["hello", "abrollback"]
restart = "never"
backoff_ms = 100
EOF
cat > "$INITRAMFS/boot/hasardos.bootstate" <<'EOF'
active = "a"
attempted = "b"
confirmed = false
attempts = 3
EOF
;;
rtlatency)
cat > "$INITRAMFS/etc/hasardos/services/rtlatency.toml" <<'EOF'
[service]
name = "rtlatency"
command = "/bin/service-test"
args = ["--latency", "1000", "1"]
restart = "never"
backoff_ms = 100
EOF
;;
invalid)
cat > "$INITRAMFS/etc/hasardos/services/invalid.toml" <<'EOF'
[service
name = "broken"
EOF
;;
*)
printf 'Unknown HASARDOS_SCENARIO: %s\n' "$SCENARIO" >&2
exit 1
;;
esac

cd "$INITRAMFS"
find . -type d -exec chmod 0755 {} +
find . -type f -exec chmod 0644 {} +
chmod 0755 ./init ./bin/service-test ./bin/hasardos ./bin/busybox ./sbin/iptables ./usr/share/udhcpc/default.script ./lib64/ld-linux-x86-64.so.2
find . -print0 \
    | sort -z \
    | cpio --reproducible --owner=0:0 --null --create --format=newc --quiet \
    | python3 "$ROOT_DIR/scripts/normalize-cpio.py" - "$OUTPUT"

printf 'Initramfs created: %s\n' "$OUTPUT"
