FROM docker.io/library/alpine@sha256:9db2934886712d877c932e07249c75a59e6ca27adfbccc05261987a17bef2d63

RUN apk add --no-cache \
        apk-tools ca-certificates dbus font-dejavu gtk+3.0 mesa mesa-dri-gallium mesa-gles \
        mesa-gl py3-qt6 python3 qt6-qtwayland zenity \
    && rm -rf /var/cache/apk/* \
    && adduser -D -u 1000 -s /bin/sh ubuntu

USER 1000
WORKDIR /home/ubuntu
CMD ["zenity", "--info", "--text", "AIO Alpine fixture"]
