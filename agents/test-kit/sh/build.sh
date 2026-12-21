#!/bin/bash
# build.sh: a Debug build of the app into $KIT_SCRATCH/appbuild, with the release backend and vicerpf in its tools folder.
# Build those first: cargo build --release in backend/ and in third_party/vicerpf/.
S=${KIT_SCRATCH:?set KIT_SCRATCH to your scratchpad}; REPO=$(cd "$(dirname "$0")/../../.." && pwd); cd "$REPO"
dotnet build app/GTA6TechStudio -c Debug -o "$(cygpath -w $S/appbuild)" -v q -nologo 2>&1 | grep -E "error|warn|Elapsed" | sort -u | cut -c1-330 | head -${1:-20}
cp backend/target/release/gta6ts-core.exe third_party/vicerpf/target/release/vicerpf.exe $S/appbuild/tools/
