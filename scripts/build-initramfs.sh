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
if [ ! -f "$INITRAMFS/boot/hasardos.bootstate" ]; then
cat > "$INITRAMFS/boot/hasardos.bootstate" <<'EOF'
active = "a"
confirmed = true
attempts = 0
EOF
fi
rm -f "$INITRAMFS/init"
cp "$ROOT_DIR/target/$TARGET/release/init" "$INITRAMFS/init"
chmod 0755 "$INITRAMFS/init"

mkdir -p "$INITRAMFS/bin" "$INITRAMFS/etc/hasardos/services"
mkdir -p "$INITRAMFS/run/hasardos"
rm -f "$INITRAMFS/etc/hasardos/services/"*.toml
cp "$ROOT_DIR/target/$TARGET/release/service-test" "$INITRAMFS/bin/service-test"
chmod 0755 "$INITRAMFS/bin/service-test"

case "$SCENARIO" in
default)
cat > "$INITRAMFS/etc/hasardos/services/test.toml" <<'EOF'
[service]
name = "service-test"
command = "/bin/service-test"
args = ["hello", "hasardos"]
restart = "always"
backoff_ms = 250
EOF
cat > "$INITRAMFS/etc/hasardos/services/crash-test.toml" <<'EOF'
[service]
name = "crash-test"
command = "/bin/service-test"
args = ["--exit-after-ms", "500"]
restart = "on-failure"
backoff_ms = 250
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
chmod 0755 ./init ./bin/service-test
find . -print0 \
    | sort -z \
    | cpio --reproducible --owner=0:0 --null --create --format=newc --quiet \
    | python3 "$ROOT_DIR/scripts/normalize-cpio.py" - "$OUTPUT"

printf 'Initramfs created: %s\n' "$OUTPUT"
