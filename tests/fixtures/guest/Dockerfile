FROM docker.io/library/ubuntu@sha256:b7521181b30c566b297c6b60a0a59124213353c05552c67c76285ffef2866486
ENV DEBIAN_FRONTEND=noninteractive
RUN apt-get update && apt-get install -y --no-install-recommends \
    libgtk-3-0 libgtk-3-bin gtk-3-examples zenity \
    libqt5widgets5 libqt5gui5 libqt5core5a qml-module-qtquick2 qml-module-qtquick-window2 qml-module-qtquick-controls2 qml-module-qtquick-dialogs qmlscene qtwayland5 \
    fonts-dejavu-core ca-certificates && rm -rf /var/lib/apt/lists/*
USER 1000
WORKDIR /home/ubuntu
CMD ["zenity", "--info", "--text", "AIO guest fixture"]
