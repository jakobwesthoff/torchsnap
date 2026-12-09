#!/usr/bin/env bash
# Runs one command and measures what it costs: wall time, bytes written to
# each SSD, swap-out, and the lowest MemAvailable seen. It is the Linux
# counterpart of the Mac logbook's ioreg/vm_stat meters.
#
# Usage: measure-run.sh <label> <dir> <command> [args...]
#
# Output goes to the terminal and to logs/<timestamp>-<label>.log. One
# summary row is appended to measurements.tsv. A file <log>.done appears
# when the run is over, so a waiting session can tell it finished.
#
# The disk counters are machine-wide: anything else writing at the same
# time is counted too, so the row is only clean on an otherwise idle box.
set -euo pipefail

if [[ $# -lt 3 ]]; then
  echo "usage: $0 <label> <dir> <command> [args...]" >&2
  exit 2
fi

label="$1"
dir="$2"
shift 2

logbook=/home/jakob/playground/2026_11_25_torchsnap-rewrite-linux
stamp=$(date +%Y%m%dT%H%M%S)
log="$logbook/logs/$stamp-$label.log"
samples="$logbook/logs/$stamp-$label.mem.tsv"
tsv="$logbook/measurements.tsv"
mkdir -p "$logbook/logs"

# The kernel counts written sectors in field 7 of /sys/block/<dev>/stat,
# always in 512-byte units whatever the device's real sector size.
disks=(sda sdb nvme0n1)
sectors_written() {
  awk '{print $7}' "/sys/block/$1/stat"
}
swap_out_pages() {
  awk '$1 == "pswpout" {print $2}' /proc/vmstat
}
mem_available_kb() {
  awk '$1 == "MemAvailable:" {print $2}' /proc/meminfo
}

declare -A before
for d in "${disks[@]}"; do before[$d]=$(sectors_written "$d"); done
swap_before=$(swap_out_pages)

# Memory is sampled every two seconds in the background; the minimum of
# MemAvailable is the run's memory peak as the rest of the machine sees it.
(
  while true; do
    printf '%s\t%s\n' "$(date +%s)" "$(mem_available_kb)"
    sleep 2
  done
) >"$samples" &
sampler=$!
trap 'kill "$sampler" 2>/dev/null || true' EXIT

{
  echo "# label:   $label"
  echo "# dir:     $dir"
  echo "# command: $*"
  echo "# start:   $(date --iso-8601=seconds)"
} | tee "$log"

start=$(date +%s.%N)
set +e
# Cargo turns off colour when its output is piped; forcing it keeps the
# tmux window readable. The log then holds ANSI codes, which less -R shows.
(cd "$dir" && CARGO_TERM_COLOR=always "$@") 2>&1 | tee -a "$log"
rc=${PIPESTATUS[0]}
set -e
end=$(date +%s.%N)

kill "$sampler" 2>/dev/null || true
wait "$sampler" 2>/dev/null || true

elapsed=$(awk -v a="$start" -v b="$end" 'BEGIN {printf "%.0f", b - a}')
swap_after=$(swap_out_pages)
page_kb=$(($(getconf PAGESIZE) / 1024))
swap_gb=$(awk -v p="$((swap_after - swap_before))" -v k="$page_kb" \
  'BEGIN {printf "%.2f", p * k / 1048576}')
min_avail_gb=$(awk 'NR == 1 || $2 < m {m = $2} END {printf "%.1f", m / 1048576}' "$samples")

per_disk=""
total_sectors=0
for d in "${disks[@]}"; do
  delta=$(($(sectors_written "$d") - before[$d]))
  total_sectors=$((total_sectors + delta))
  per_disk+="$d=$(awk -v s="$delta" 'BEGIN {printf "%.2f", s * 512 / 1e9}')GB "
done
total_gb=$(awk -v s="$total_sectors" 'BEGIN {printf "%.2f", s * 512 / 1e9}')

{
  echo
  echo "# end:     $(date --iso-8601=seconds)"
  echo "# exit:    $rc"
  echo "# elapsed: ${elapsed}s"
  echo "# written: ${total_gb} GB (${per_disk% })"
  echo "# swapped out: ${swap_gb} GB, lowest MemAvailable: ${min_avail_gb} GB"
} | tee -a "$log"

if [[ ! -e "$tsv" ]]; then
  printf 'start\tlabel\texit\tseconds\tgb_written\tper_disk\tgb_swapped_out\tgb_min_available\tcommand\n' >"$tsv"
fi
printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n' "$stamp" "$label" "$rc" "$elapsed" \
  "$total_gb" "${per_disk% }" "$swap_gb" "$min_avail_gb" "$*" >>"$tsv"

touch "$log.done"
exit "$rc"
