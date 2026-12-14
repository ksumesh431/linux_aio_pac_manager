FROM ghcr.io/void-linux/void-glibc@sha256:7eb55c4f61cd20f71945769737252f65a9b247bbbd66d899e7080bac5326f243

RUN xbps-install -Syu xbps >/dev/null 2>&1 || true \
    && xbps-install -Sy zenity gtk+3 python3 python3-pyqt6 python3-pyqt6-gui python3-pyqt6-widgets qt6-wayland \
        dejavu-fonts-ttf mesa-dri dbus ca-certificates shadow >/dev/null 2>&1 \
    && useradd -m -u 1000 -s /bin/sh ubuntu

USER 1000
WORKDIR /home/ubuntu
CMD ["zenity", "--info", "--text", "AIO Void fixture"]
