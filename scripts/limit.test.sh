#!/usr/bin/env bash
set -u
cd "$(dirname "$0")/.."
fail=0
check() { [ "$2" = "$3" ] && echo "ok   $1" || { echo "FAIL $1: expected $3, got $2"; fail=1; }; }

scripts/limit true;                                  check "passes success through" $? 0
scripts/limit sh -c 'exit 7';                        check "passes exit code through" $? 7
LIMIT_MIN_DISK_GB=999999 scripts/limit true 2>/dev/null; check "refuses low disk" $? 3
LIMIT_MIN_RAM_GB=999999 scripts/limit true 2>/dev/null;  check "refuses low memory" $? 3
max=$(scripts/limit sh -c 'cat /sys/fs/cgroup$(cut -d: -f3 /proc/self/cgroup)/memory.max')
check "sets memory limit" "$max" 17179869184
scripts/limit sleep 3 & sleep 1
scripts/limit true 2>/dev/null;                      check "refuses a second run" $? 4
wait
exit $fail
