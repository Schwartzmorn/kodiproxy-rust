FROM ghcr.io/cross-rs/aarch64-unknown-linux-gnu:main

RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl gnupg pkg-config

RUN mkdir -p /tmp/trixie-keys /usr/share/keyrings \
    && curl --fail --location --silent --show-error https://ftp-master.debian.org/keys/archive-key-13.asc \
        -o /tmp/trixie-keys/archive-key-13.asc \
    && curl --fail --location --silent --show-error https://ftp-master.debian.org/keys/archive-key-13-security.asc \
        -o /tmp/trixie-keys/archive-key-13-security.asc \
    && curl --fail --location --silent --show-error https://ftp-master.debian.org/keys/release-13.asc \
        -o /tmp/trixie-keys/release-13.asc \
    && cat /tmp/trixie-keys/*.asc | gpg --batch --yes --dearmor \
        --output /usr/share/keyrings/debian-archive-trixie.gpg \
    && rm -rf /tmp/trixie-keys

RUN dpkg --add-architecture arm64 \
    && printf 'deb [arch=arm64 signed-by=/usr/share/keyrings/debian-archive-trixie.gpg] http://deb.debian.org/debian trixie main\n' \
        > /etc/apt/sources.list.d/trixie-arm64.list \
    && apt-get update \
    && mkdir -p /tmp/raspbian-debs /opt/raspbian-sysroot \
    && cd /tmp/raspbian-debs \
    && apt-get download \
        libcec-dev:arm64 \
        libcec7:arm64 \
        libp8-platform2:arm64 \
        libudev1:arm64 \
        libdbus-1-dev:arm64 \
        libdbus-1-3:arm64 \
        libsystemd-dev:arm64 \
        libsystemd0:arm64 \
        libcap2:arm64 \
        libsqlite3-dev:arm64 \
        libsqlite3-0:arm64 \
    && for package in ./*.deb; do dpkg-deb -x "$package" /opt/raspbian-sysroot; done \
    && test -e /opt/raspbian-sysroot/usr/lib/aarch64-linux-gnu/libcec.so.7 \
    && rm -rf /tmp/raspbian-debs \
    && rm -rf /var/lib/apt/lists/*

ENV PKG_CONFIG_ALLOW_CROSS=1 \
    PKG_CONFIG_LIBDIR=/opt/raspbian-sysroot/usr/lib/aarch64-linux-gnu/pkgconfig:/opt/raspbian-sysroot/usr/share/pkgconfig \
    PKG_CONFIG_SYSROOT_DIR=/opt/raspbian-sysroot \
    CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_RUSTFLAGS="-L native=/opt/raspbian-sysroot/usr/lib/aarch64-linux-gnu -C link-arg=-Wl,-rpath-link,/opt/raspbian-sysroot/usr/lib/aarch64-linux-gnu"