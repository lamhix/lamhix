# A distribution with the desktops to try Lamhix on. run.sh builds it: BASE is the image of
# the distribution, DESKTOPS what setup.sh installs on it.
ARG BASE
FROM ${BASE}
ARG DESKTOPS
COPY setup.sh /setup.sh
RUN sh /setup.sh ${DESKTOPS}
COPY terminals.sh /terminals.sh
RUN sh /terminals.sh ${DESKTOPS}
ENV LANG=C.UTF-8
WORKDIR /home/ann
