#!/bin/sh
set -eu

case "${1:-}" in
    install|upgrade|remove|deconfigure) ;;
    *) exit 0 ;;
esac

if grep -q ' /usr/lib/@PACKAGE@/' /proc/[0-9]*/maps 2>/dev/null; then
    echo 'Quit @PACKAGE@ and stop its server before upgrading or removing it.' >&2
    echo 'Stopping the server ends its running terminals; no processes were stopped automatically.' >&2
    exit 1
fi
