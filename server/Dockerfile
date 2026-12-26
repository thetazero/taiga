# The server in a container, as thetazero/box runs it: read-only but for /data, where its world is, with TCP port 24543, and /metrics on 24544.
# `container.sh` builds it. As new as what the release is built on.
FROM ubuntu:24.04
COPY taiga-server /usr/local/bin/
RUN install -d -o 1000 -g 1000 /data
USER 1000:1000
EXPOSE 24543 24544
# Without TAIGA_PASSWORD, it's given an empty password, and refuses to start.
CMD ["sh", "-c", "exec taiga-server /data/Server.taiga --password \"$TAIGA_PASSWORD\" ${TAIGA_WHITELIST:+--whitelist \"$TAIGA_WHITELIST\"} ${TAIGA_OPENS:+--opens \"$TAIGA_OPENS\"}"]
