#!/bin/sh
# When our server opens, for the page to count down to. Empty without that.
echo "${TAIGA_OPENS:-}" > /tmp/opens
