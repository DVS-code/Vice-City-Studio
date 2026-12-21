#!/bin/bash
# app.sh <name> <timeout s>: runs the test commands in $KIT_SCRATCH/t/<name>.txt in the hidden app ($KIT_SCRATCH/appbuild),
# with settings, work and mods folders of the test's own under $KIT_SCRATCH (make data/settings.json point there first).
S=${KIT_SCRATCH:?set KIT_SCRATCH to your scratchpad}; KIT=$(cd "$(dirname "$0")/.." && pwd)
export KIT_APP="$(cygpath -w $S/appbuild)" KIT_COMMANDS="$(cygpath -w $S/t/$1.txt)" KIT_DATA="$(cygpath -w $S/data)" VCS_DOCUMENTS="$(cygpath -w $S/docs)"
powershell -NoProfile -ExecutionPolicy Bypass -File "$(cygpath -w "$KIT/hidden.ps1")" -Script "$(cygpath -w "$KIT/app-run.ps1")" -Own "$KIT_APP" -TimeoutSec $2 2>&1 | tail -3
cut -c1-900 $S/t/$1.txt.log
