#!/bin/sh
# CI has cargo compile our own crates through this, without optimizing each across its parts once more: that took almost half
# of the time to compile taiga-sim. As a setting of the profile, it would be for the dependencies too, which would have to be
# compiled again instead of coming from the cache.
exec "$@" -C lto=off
