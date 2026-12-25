#!/bin/sh
# A stand-in for the `claude` CLI that only writes its arguments, NUL between them, to `args` in the folder it runs in.
printf '%s\0' "$@" >args
