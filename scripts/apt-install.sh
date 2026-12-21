#!/bin/bash
set -euo pipefail

if [[ $# -eq 0 ]]; then
    echo "usage: $0 PACKAGE..." >&2
    exit 2
fi

if [[ "${GITHUB_ACTIONS:-}" == true ]]; then
    grep -rlZ packages.microsoft.com /etc/apt/sources.list.d | xargs -0 -r sudo rm -f || true
fi

options=(-o Acquire::Retries=3 -o Acquire::http::Timeout=30 -o Acquire::https::Timeout=30)
for attempt in 1 2 3; do
    if sudo apt-get "${options[@]}" update &&
        sudo apt-get "${options[@]}" install -y "$@"; then
        exit 0
    fi
    echo "apt-get failed (attempt $attempt of 3)" >&2
    sleep $((attempt * 10))
done
exit 1
