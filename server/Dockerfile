# The server in a container, as thetazero/box runs it: read-only but for /data, where its world is, with TCP port 24543.
# `container.sh` builds it. As new as what the release is built on.
FROM ubuntu:24.04
COPY taiga-server /usr/local/bin/
RUN install -d -o 1000 -g 1000 /data
USER 1000:1000
# It has to be given one: it doesn't start with this.
ENV TAIGA_PASSWORD=""
EXPOSE 24543
CMD ["taiga-server", "/data/Server.taiga"]
