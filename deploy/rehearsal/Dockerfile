# A fresh Ubuntu server with systemd, only for scripts/rehearse.
FROM ubuntu:26.04
RUN apt-get update -q && apt-get install -yq --no-install-recommends systemd systemd-sysv dbus iproute2 curl age
# Only downloaded, so that the rehearsal starts from a bare server without loading them each time.
RUN apt-get install -yq --no-install-recommends --download-only postgresql caddy ca-certificates openssl ufw unattended-upgrades
STOPSIGNAL SIGRTMIN+3
CMD ["/sbin/init"]
