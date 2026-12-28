#!/usr/bin/env python3
"""CI has cargo compile our own crates through this, without optimizing each across its parts once more: that took almost half
of the time to compile taiga-sim. As a setting of the profile, it would be for the dependencies too, which would have to be
compiled again instead of coming from the cache.

It isn't for `sh`, which would lose what cargo sets with a dash in its name, like `CARGO_BIN_EXE_taiga-server`."""

import os
import sys

os.execvp(sys.argv[1], [*sys.argv[1:], "-C", "lto=off"])
