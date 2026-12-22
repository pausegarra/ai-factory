FROM ubuntu:22.04
ENV DEBIAN_FRONTEND=noninteractive
RUN apt-get update && apt-get install -y --no-install-recommends \
    build-essential ca-certificates curl file git libayatana-appindicator3-dev \
    libgtk-3-dev libssl-dev libxkbcommon-x11-dev libwayland-dev \
    libfontconfig1-dev libxcb-xkb-dev libvulkan-dev libnotify-bin \
    libclang-dev cmake pkg-config xz-utils libfuse2 libdbus-1-dev \
    && rm -rf /var/lib/apt/lists/*
ARG RUST_VERSION=1.100.1
ENV RUSTUP_HOME=/opt/rustup CARGO_HOME=/opt/cargo
ENV PATH=/opt/cargo/bin:/usr/local/bin:/usr/bin:/bin
RUN curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain "${RUST_VERSION}"
WORKDIR /work
