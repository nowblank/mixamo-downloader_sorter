#!/usr/bin/env bash
# Lets a finished program log in through a real browser and download everything from a made-up Mixamo.
#   try-program.sh <made-up-mixamo> <program> <folder for the results>
set -euo pipefail
LOG_IN_BY_ITSELF=1 "$1" > address.txt &
server=$!
trap 'kill $server' EXIT
for _ in $(seq 50); do [ -s address.txt ] && break; sleep 0.2; done
MDS_SITE=$(tr -d '\r\n' < address.txt)
export MDS_SITE
echo "Made-up Mixamo at $MDS_SITE"
code=0
"$2" --check "$3" || code=$?
cat "$3/window.txt"
echo "The program ended with code $code"
exit $code
