FROM docker.io/library/archlinux@sha256:0324bd70c1c4b19f8fbaf4e3e288445ca85fda2b511567e8696e6c395e6c6917

RUN pacman -Syu --noconfirm --needed \
    && pacman -S --noconfirm --needed base-devel fakeroot git \
    && pacman -Scc --noconfirm \
    && useradd --create-home --uid 1000 --shell /bin/bash builder

USER 1000
WORKDIR /home/builder
CMD ["/bin/sleep", "3600"]
