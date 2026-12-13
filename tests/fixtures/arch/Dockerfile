FROM docker.io/library/archlinux@sha256:0324bd70c1c4b19f8fbaf4e3e288445ca85fda2b511567e8696e6c395e6c6917

RUN pacman -Syu --noconfirm --needed \
    && pacman -S --noconfirm --needed \
        zenity gtk3 python-pyqt6 qt6-wayland mesa libglvnd fontconfig ttf-dejavu \
        python gnupg libarchive zstd xz bzip2 \
    && pacman -Scc --noconfirm \
    && useradd --create-home --uid 1000 --shell /bin/bash ubuntu

USER 1000
WORKDIR /home/ubuntu
CMD ["zenity", "--info", "--text", "AIO Arch fixture"]
