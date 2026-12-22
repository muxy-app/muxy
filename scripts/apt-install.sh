#!/bin/bash
set -euo pipefail

if [[ $# -eq 0 ]]; then
    echo "usage: $0 PACKAGE..." >&2
    exit 2
fi

as_root() {
    if [[ "$EUID" -eq 0 ]]; then
        "$@"
    else
        sudo "$@"
    fi
}

if [[ "${GITHUB_ACTIONS:-}" == true ]]; then
    grep -rlZ packages.microsoft.com /etc/apt/sources.list.d | xargs -0 -r sudo rm -f || true
fi

MIRRORS=/etc/apt/apt-mirrors.txt
leave_azure_mirror() {
    if [[ -f "$MIRRORS" ]] && grep -qv azure "$MIRRORS"; then
        as_root sed -i /azure/d "$MIRRORS"
    fi
}

options=(-o Acquire::Retries=3 -o Acquire::http::Timeout=30 -o Acquire::https::Timeout=30)
download_seconds=(90 180 0)
for attempt in 1 2 3; do
    limit=(timeout --kill-after=10 "${download_seconds[attempt - 1]}")
    if as_root "${limit[@]}" apt-get "${options[@]}" update &&
        as_root "${limit[@]}" apt-get "${options[@]}" install -y --download-only "$@" &&
        as_root apt-get "${options[@]}" install -y "$@"; then
        exit 0
    fi
    echo "apt-get failed or downloaded too slowly (attempt $attempt of 3)" >&2
    if [[ "$attempt" -lt 3 ]]; then
        leave_azure_mirror
        sleep $((attempt * 10))
    fi
done
exit 1
