# https://taiga.losha.dev, as thetazero/box runs it: read-only, on port 8080.
FROM nginxinc/nginx-unprivileged:1.29-alpine
# The release that the page is for, like 0.8.0: what its buttons download.
ARG VERSION
COPY font.woff2 /usr/share/nginx/html/
COPY pictures /usr/share/nginx/html/pictures
# With TAIGA_OPENS, the page counts down to when our server opens. It's the same as that server is given.
COPY nginx.conf /etc/nginx/conf.d/default.conf
COPY --chmod=755 opens.sh /docker-entrypoint.d/
COPY index.html /tmp/
USER root
RUN test -n "$VERSION" && sed "s/{version}/$VERSION/g" /tmp/index.html > /usr/share/nginx/html/index.html && rm /tmp/index.html
USER nginx
