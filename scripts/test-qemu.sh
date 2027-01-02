#!/usr/bin/env sh
set -eu

ROOT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)

if [ -n "${KERNEL:-}" ]; then
    KERNEL_PATH=$KERNEL
elif [ -f "$ROOT_DIR/kernel/bzImage" ]; then
    KERNEL_PATH="$ROOT_DIR/kernel/bzImage"
else
    KERNEL_PATH=""
    for candidate in /boot/vmlinuz-*; do
        [ -f "$candidate" ] || continue
        KERNEL_PATH=$candidate
        break
    done
fi

if [ -z "$KERNEL_PATH" ] || [ ! -f "$KERNEL_PATH" ]; then
    printf 'Kernel not found. Set KERNEL=/path/to/bzImage.\n' >&2
    exit 1
fi

run_scenario() {
    scenario=$1
    timeout_seconds=$2
    log="$ROOT_DIR/build/qemu-$scenario.log"
    extra_append=
    no_reboot=-no-reboot
    if [ "$scenario" = watchdog-starve ]; then
        extra_append="hasardos.test-watchdog=starve"
        no_reboot=
    fi

    HASARDOS_SCENARIO=$scenario "$ROOT_DIR/scripts/build-initramfs.sh" >/dev/null
    timeout --signal=TERM "$timeout_seconds" qemu-system-x86_64 \
        -machine q35 \
        -m 128M \
        -nographic \
        $no_reboot \
        -kernel "$KERNEL_PATH" \
        -initrd "$ROOT_DIR/build/initramfs.cpio.gz" \
        -append "console=ttyS0 rdinit=/init panic=-1 $extra_append" \
        >"$log" 2>&1 || status=$?

    status=${status:-0}
    if [ "$status" -ne 0 ] && [ "$status" -ne 124 ]; then
        printf 'QEMU scenario %s exited unexpectedly with status %s\n' "$scenario" "$status" >&2
        tail -n 30 "$log" >&2
        exit 1
    fi
}

status=0
run_scenario shutdown 8
grep -Fq "HasardOS init: shutdown requested" "$ROOT_DIR/build/qemu-shutdown.log"
grep -Fq "HasardOS init: shutdown complete" "$ROOT_DIR/build/qemu-shutdown.log"
printf 'PASS shutdown: SIGTERM reaches PID 1 and reaps the service\n'

status=0
run_scenario orphan 8
grep -Fq "spawned orphan pid" "$ROOT_DIR/build/qemu-orphan.log"
grep -Fq "reaped orphan pid" "$ROOT_DIR/build/qemu-orphan.log"
printf 'PASS orphan: init adopts and reaps the orphan process\n'

status=0
run_scenario invalid 12
grep -Fq "invalid TOML" "$ROOT_DIR/build/qemu-invalid.log"
printf 'PASS invalid configuration: init rejects malformed TOML before starting services\n'

status=0
run_scenario delay 12
grep -Fq "scheduling delay-test restart in 200 ms" "$ROOT_DIR/build/qemu-delay.log"
grep -Fq "scheduling delay-test restart in 400 ms" "$ROOT_DIR/build/qemu-delay.log"
grep -Fq "restarted delay-test" "$ROOT_DIR/build/qemu-delay.log"
printf 'PASS restart delay: 200 ms base backoff increases to 400 ms\n'

status=0
run_scenario timer 12
grep -Fq "timer wake started timer-test" "$ROOT_DIR/build/qemu-timer.log"
grep -Fq "restarted timer-test" "$ROOT_DIR/build/qemu-timer.log"
printf 'PASS timer: one instance is coalesced and restarted once after a pending wake\n'

status=0
run_scenario escalate 18
grep -Fq "service pid" "$ROOT_DIR/build/qemu-escalate.log"
grep -Fq "child pid" "$ROOT_DIR/build/qemu-escalate.log"
grep -Fq "process group" "$ROOT_DIR/build/qemu-escalate.log"
grep -Fq "after SIGKILL" "$ROOT_DIR/build/qemu-escalate.log"
printf 'PASS escalation: service and child share a process group and receive SIGKILL after grace\n'

status=0
run_scenario socket 12
grep -Fq "connected to socket /run/hasardos/socket-test.sock" "$ROOT_DIR/build/qemu-socket.log"
grep -Fq "socket wake started socket-test" "$ROOT_DIR/build/qemu-socket.log"
grep -Fq "socket listener inherited at fd 3" "$ROOT_DIR/build/qemu-socket.log"
printf 'PASS socket: listener wakes one stopped service and is inherited at fd 3\n'

status=0
run_scenario cgroup 12
grep -Fq "cgroup=0::/hasardos/cgroup-test" "$ROOT_DIR/build/qemu-cgroup.log"
grep -Fq "memory.max=33554432" "$ROOT_DIR/build/qemu-cgroup.log"
grep -Fq "pids.max=8" "$ROOT_DIR/build/qemu-cgroup.log"
grep -Fq "cpu.max=25000 100000" "$ROOT_DIR/build/qemu-cgroup.log"
printf 'PASS cgroups: service is isolated with memory, pids and CPU limits\n'

status=0
run_scenario isolation 12
grep -Fq "NSpid:" "$ROOT_DIR/build/qemu-isolation.log"
grep -Eq "NSpid:[[:space:]]+1" "$ROOT_DIR/build/qemu-isolation.log"
grep -Fq "hostname=hasardos-isolated" "$ROOT_DIR/build/qemu-isolation.log"
grep -Fq "namespace pid=" "$ROOT_DIR/build/qemu-isolation.log"
grep -Fq "namespace mnt=" "$ROOT_DIR/build/qemu-isolation.log"
grep -Fq "namespace uts=" "$ROOT_DIR/build/qemu-isolation.log"
grep -Fq "namespace ipc=" "$ROOT_DIR/build/qemu-isolation.log"
grep -Fq "namespace net=" "$ROOT_DIR/build/qemu-isolation.log"
printf 'PASS isolation: PID, mount, UTS, IPC and network namespaces are entered\n'

status=0
run_scenario seccomp 12
grep -Fq "seccomp allowed service running" "$ROOT_DIR/build/qemu-seccomp.log"
grep -Fq "seccomp denial call starting" "$ROOT_DIR/build/qemu-seccomp.log"
grep -Fq "seccomp-denied" "$ROOT_DIR/build/qemu-seccomp.log"
printf 'PASS seccomp: allowed service runs and denied syscall kills the service\n'

status=0
run_scenario abboot 12
grep -Fq "selected boot slot b" "$ROOT_DIR/build/qemu-abboot.log"
grep -Fq "boot slot confirmed after stability period" "$ROOT_DIR/build/qemu-abboot.log"
printf 'PASS abboot: candidate slot b is selected and confirmed after stability\n'

status=0
run_scenario abrollback 12
grep -Fq "selected boot slot a" "$ROOT_DIR/build/qemu-abrollback.log"
grep -Fq "rollback limit reached" "$ROOT_DIR/build/qemu-abrollback.log"
printf 'PASS abrollback: third failed attempt returns to active slot a\n'

status=0
run_scenario rtlatency 12
grep -E "latency count=1000 period_ms=1 avg_us=[0-9]+ max_us=[0-9]+" "$ROOT_DIR/build/qemu-rtlatency.log"
printf 'PASS latency: service scheduling overshoot measurement completed\n'

status=0
run_scenario network 12
grep -Fq "network policy active for network-test" "$ROOT_DIR/build/qemu-network.log"
grep -Fq "netns-case=network-policy netns=net:[" "$ROOT_DIR/build/qemu-network.log"
grep -Fq "cannot apply network policy" "$ROOT_DIR/build/qemu-network.log" && exit 1 || true
printf 'PASS network: deny-default iptables policy loads from PID 1\n'

status=0
run_scenario dhcp 12
grep -Fq "network policy active for dhcp-test" "$ROOT_DIR/build/qemu-dhcp.log"
grep -Fq "lease of" "$ROOT_DIR/build/qemu-dhcp.log"
grep -Fq "cannot apply network policy" "$ROOT_DIR/build/qemu-dhcp.log" && exit 1 || true
printf 'PASS dhcp: lease is obtained and network policy is applied\n'

status=0
run_scenario storage 12
grep -Fq "cannot apply storage" "$ROOT_DIR/build/qemu-storage.log"
printf 'PASS storage: missing explicit device fails closed\n'

status=0
run_scenario storage-conflict 12
grep -Fq "conflicting storage mount for storage-b" "$ROOT_DIR/build/qemu-storage-conflict.log"
grep -Fq "started storage-a" "$ROOT_DIR/build/qemu-storage-conflict.log" && exit 1 || true
grep -Fq "started storage-b" "$ROOT_DIR/build/qemu-storage-conflict.log" && exit 1 || true
printf 'PASS storage: conflicting declarations are rejected before service start\n'

status=0
run_scenario watchdog 10
grep -Fq "watchdog active, feed every 500 ms" "$ROOT_DIR/build/qemu-watchdog.log"
grep -Fq "cannot initialize watchdog" "$ROOT_DIR/build/qemu-watchdog.log" && exit 1 || true
printf 'PASS watchdog: softdog is opened and fed by PID 1\n'

status=0
run_scenario watchdog-starve 20
watchdog_starts=$(grep -Fc "HasardOS init: PID 1 started" "$ROOT_DIR/build/qemu-watchdog-starve.log")
if [ "$watchdog_starts" -lt 2 ]; then
    printf 'Watchdog did not reboot the VM after feed starvation\n' >&2
    exit 1
fi
printf 'PASS watchdog: missing feeds reset QEMU and boot it again\n'

status=0
run_scenario logs 12
grep -Fq "HasardOS demo: service logs readable" "$ROOT_DIR/build/qemu-logs.log"
grep -Fq "HasardOS demo: service log rotation verified" "$ROOT_DIR/build/qemu-logs.log"
printf 'PASS logs: per-service files are readable and rotate by size\n'

status=0
run_scenario traffic 12
grep -Fq "TCP listen 0.0.0.0:14443" "$ROOT_DIR/build/qemu-traffic.log"
grep -Fq "UDP listen 0.0.0.0:15353" "$ROOT_DIR/build/qemu-traffic.log"
grep -Fq "TCP client received HASARDOS-TCP-ACK" "$ROOT_DIR/build/qemu-traffic.log"
grep -Fq "UDP client received HASARDOS-UDP-ACK" "$ROOT_DIR/build/qemu-traffic.log"
grep -Fq "TCP client denied/filtered" "$ROOT_DIR/build/qemu-traffic.log"
tcp_server_ns=$(grep -o 'netns-case=tcp-server netns=net:\[[0-9]*\]' "$ROOT_DIR/build/qemu-traffic.log" | tail -n 1)
tcp_client_ns=$(grep -o 'netns-case=tcp-client netns=net:\[[0-9]*\]' "$ROOT_DIR/build/qemu-traffic.log" | tail -n 1)
udp_server_ns=$(grep -o 'netns-case=udp-server netns=net:\[[0-9]*\]' "$ROOT_DIR/build/qemu-traffic.log" | tail -n 1)
udp_client_ns=$(grep -o 'netns-case=udp-client netns=net:\[[0-9]*\]' "$ROOT_DIR/build/qemu-traffic.log" | tail -n 1)
if [ -z "$tcp_server_ns" ] || [ -z "$tcp_client_ns" ] ||
    [ -z "$udp_server_ns" ] || [ -z "$udp_client_ns" ]
then
    printf 'Traffic services did not report network namespaces\n' >&2
    exit 1
fi
if [ "$tcp_server_ns" = "$tcp_client_ns" ] || [ "$udp_server_ns" = "$udp_client_ns" ]; then
    printf 'Traffic client and server shared a network namespace\n' >&2
    exit 1
fi
printf 'PASS traffic: per-service TCP/UDP policies and namespaces are isolated\n'
