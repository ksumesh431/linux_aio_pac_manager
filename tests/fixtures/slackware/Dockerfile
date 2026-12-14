FROM docker.io/vbatts/slackware@sha256:93515a709cf6f12ca093f728b3716afad40b9ed92198feb439e939e6859e0df7

COPY packages.txt /tmp/packages.txt

RUN cd /tmp \
    && while read -r package; do \
         base=$(basename "$package"); \
         wget --no-check-certificate -q -O "/tmp/$base" "https://mirror.csclub.uwaterloo.ca/slackware/slackware64-15.0/${package#./}" \
         && installpkg --terse "/tmp/$base"; \
         rm -f "/tmp/$base"; \
       done < packages.txt \
    && rm -f /tmp/packages.txt \
    && useradd -m -u 1000 -s /bin/bash ubuntu

USER 1000
WORKDIR /home/ubuntu
CMD ["python3", "-c", "print('AIO Slackware fixture')"]
