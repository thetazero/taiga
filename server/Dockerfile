# The server in a container, as thetazero/box runs it: read-only but for /data, where its world is, with TCP port 24543, and /metrics on 24544.
# `container.sh` builds it. As new as what the release is built on.
FROM ubuntu:24.04
COPY taiga-server /usr/local/bin/
RUN install -d -o 1000 -g 1000 /data
USER 1000:1000
EXPOSE 24543 24544
# Without another one, it's given this empty password, and refuses to start.
ENV TAIGA_PASSWORD=
CMD ["taiga-server", "/data/Server.taiga"]
