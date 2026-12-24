# The containers of the server image. deploy/image/build puts them into LinuxKit.

# Every container is read-only, so each place where something is mounted has to exist in it.
FROM ubuntu:26.04@sha256:a8417def3fc37c2d8cf513fe69ef871d415a45a27847779fae461c5047710edd AS libs
RUN apt-get update -q && apt-get install -yq --no-install-recommends ca-certificates busybox-static
COPY server /out/server
# Only what the program needs. No package manager and no other tools reach the image.
RUN mkdir -p /out/bin /out/etc/ssl/certs /out/lib64 /out/tmp /out/secrets /out/run/trinday /out/run/postgresql /out/dev /out/proc /out/sys \
 && cp /etc/ssl/certs/ca-certificates.crt /out/etc/ssl/certs/ && cp "$(command -v busybox)" /out/bin/busybox && ln -s busybox /out/bin/sh \
 && for l in $(ldd /out/server | grep -oE '/[^ ]+'); do install -D "$l" "/out$l"; done \
 && printf 'trinday:x:7001:7001::/:/bin/false\n' > /out/etc/passwd && printf 'hosts: files dns\n' > /out/etc/nsswitch.conf

FROM scratch AS server
COPY --from=libs /out /
COPY empty /etc/resolv.conf
COPY supervise /bin/supervise
ENTRYPOINT ["/bin/busybox", "sh", "/bin/supervise", "/server"]

# The sign-in service. After raising the version run scripts/test-signin.
FROM ghcr.io/ferriskey/ferriskey-api:0.12.1@sha256:33b59287faaabf30f33eede4766e403bed507f3960b5744bbf3adc82ee282ae6 AS signin
COPY --from=libs /out/bin /bin
COPY --from=libs /out/secrets /secrets
COPY --from=libs /out/run /run
COPY empty /etc/resolv.conf
COPY supervise /bin/supervise
COPY signin/start /start
ENTRYPOINT ["/bin/busybox", "sh", "/bin/supervise", "/bin/busybox", "sh", "/start"]

FROM postgres:19-alpine@sha256:6b82e2d3451fb17269ec8993e3aaad8e02f8d729c8c207a0a3cb83a3e938b6b8 AS db
# Peer authentication looks the user of the other side up here.
RUN addgroup -g 7001 trinday && adduser -D -H -u 7001 -G trinday -s /sbin/nologin trinday \
 && addgroup -g 7003 ferriskey && adduser -D -H -u 7003 -G ferriskey -s /sbin/nologin ferriskey
COPY supervise /bin/supervise
COPY pg_hba.conf /etc/postgresql/pg_hba.conf
RUN printf 'create role trinday login;\ncreate database trinday owner trinday;\n' > /docker-entrypoint-initdb.d/trinday.sql
# Otherwise errors in the log quote the values, such as addresses and titles.
ENTRYPOINT ["/bin/sh", "/bin/supervise", "docker-entrypoint.sh", "postgres", "-c", "listen_addresses=", "-c", "hba_file=/etc/postgresql/pg_hba.conf", "-c", "io_method=worker", "-c", "log_error_verbosity=terse"]

FROM caddy:2-alpine@sha256:003a97808e781aa9f7e75cc2f43d34d461099031faf5e20faefb9f61126836f0 AS web
COPY supervise /bin/supervise
COPY Caddyfile /etc/caddy/Caddyfile
COPY ui /srv
COPY signin/login.html signin/link.html signin/failed.html signin/signin.js signin/signin.css signin/icon.svg signin/hanken-grotesk.woff2 /srv-signin/
COPY empty /etc/resolv.conf
RUN setcap -r /usr/bin/caddy || true
ENTRYPOINT ["/bin/sh", "/bin/supervise", "caddy", "run", "--config", "/etc/caddy/Caddyfile", "--adapter", "caddyfile"]

FROM postgres:19-alpine@sha256:6b82e2d3451fb17269ec8993e3aaad8e02f8d729c8c207a0a3cb83a3e938b6b8 AS ops
RUN apk add --no-cache openssh-server age openssl curl jq minisign zstd && sed -i 's/^root:[^:]*:/root:*:/' /etc/shadow && mkdir -p /run/sshd /run/trinday /run/postgresql /data /var/log
COPY ops/ /ops/
COPY supervise /bin/supervise
COPY config/ /config/
COPY empty /etc/resolv.conf
RUN chmod 755 /ops/* && chmod 600 /config/authorized_keys
# A key that age does not take would only show when the first backup fails.
RUN age -R /config/backup.pub < /dev/null > /dev/null
ENTRYPOINT ["/bin/sh"]
