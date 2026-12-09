#!/bin/sh
# Times what a push pays after a source change: touch src/lib.rs, then run the
# checkout's own pre-push hook with `lefthook run pre-push`, once per sample.
#
# Usage: sh scripts/measure-push.sh <checkout> <label> <samples> [<results-dir>]
#
#   checkout     the repository to measure; it needs lefthook installed
#   label        names the series in the results file and in the log names
#   samples      how many timed runs to make
#   results-dir  where results go; default ${XDG_CACHE_HOME:-~/.cache}/lager/push-timings
#
# Each sample appends a row to <results-dir>/push-timings.tsv: when (the end of
# the sample), label, commit, sample, load average before and after (1, 5 and
# 15 minutes), wall seconds, exit status and the log path. Logs sit in
# <results-dir>/logs.
# Set CARGO_TARGET_DIR to a fresh directory for a cold sample. Run it with no
# other cargo work on the machine, since load changes the timings.
# Needs python3 for sub-second timestamps.
set -u

if [ "$#" -lt 3 ] || [ "$#" -gt 4 ]; then
	echo "usage: sh scripts/measure-push.sh <checkout> <label> <samples> [<results-dir>]" >&2
	exit 2
fi
dir=$1
label=$2
samples=$3
results=${4:-${XDG_CACHE_HOME:-$HOME/.cache}/lager/push-timings}
mkdir -p "$results/logs" || exit 1
results=$(cd "$results" && pwd) || exit 1
out="$results/push-timings.tsv"
logs="$results/logs"

load() {
	if l=$(sysctl -n vm.loadavg 2>/dev/null); then
		echo "$l" | tr -d '{}' | awk '{print $1"/"$2"/"$3}'
	else
		awk '{print $1"/"$2"/"$3}' /proc/loadavg
	fi
}

[ -e "$out" ] || printf 'when\tlabel\tcommit\tsample\tload_before\tload_after\twall_s\texit\tlog\n' >"$out"
cd "$dir" || exit 1
commit=$(git rev-parse --short HEAD)
stamp=$(date '+%Y%m%d-%H%M%S')
i=1
while [ "$i" -le "$samples" ]; do
	log="$logs/$label-$stamp-$i.log"
	load_before=$(load)
	touch src/lib.rs
	start=$(python3 -c 'import time; print(time.time())')
	lefthook run pre-push >"$log" 2>&1
	rc=$?
	end=$(python3 -c 'import time; print(time.time())')
	load_after=$(load)
	wall=$(python3 -c "print(f'{$end - $start:.1f}')")
	printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n' "$(date '+%F %T')" "$label" "$commit" "$i" "$load_before" "$load_after" "$wall" "$rc" "$log" >>"$out"
	i=$((i + 1))
done
