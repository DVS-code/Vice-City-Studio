#!/bin/bash
# lmbgame.sh <shots> <seconds> <rig.lua> ['lua put before it']: one hidden, muted run of the test's own larp-more-better copy
# ($KIT_SCRATCH/lmb, see TESTING.md) with rigs/head.lua + rigs/<rig.lua> as its script and rigs/$PAD (default brake.txt) as pad.
# Frames land in $KIT_SCRATCH/lmb/<shots>, the script's log in $KIT_SCRATCH/lmb/<shots>.log.
S=${KIT_SCRATCH:?set KIT_SCRATCH to your scratchpad}; KIT=$(cd "$(dirname "$0")/.." && pwd); L=$S/lmb
{ echo "$4"; cat "$KIT/rigs/head.lua" "$KIT/rigs/$3"; } > $L/mods/vcs/rig/scripts/start.lua; cp "$KIT/rigs/${PAD:-brake.txt}" $L/in.txt
rm -rf $L/$1; rm -f $L/mods/vicerpf_mods.log
KIT_LARP="$(cygpath -w $L)" KIT_SHOTS="$1" KIT_SECONDS="$2" powershell.exe -NoProfile -ExecutionPolicy Bypass -File "$(cygpath -w "$KIT/hidden.ps1")" -Script "$(cygpath -w "$KIT/lmb-run.ps1")" -TimeoutSec $(($2+60)) -Own "$(cygpath -w $L)" 2>&1 | tail -4
tr -d '\0' < $L/mods/vicerpf_mods.log > $L/$1.log; ls $L/$1 | wc -l; grep "script start" $L/$1.log | grep -v "getting in" | tail -30 | cut -c1-200
