FROM rust:1.95-bookworm AS build
WORKDIR /src
COPY aplicativo/Cargo.toml aplicativo/Cargo.lock ./
COPY aplicativo/src/ ./src/
RUN cargo build --release --locked

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends \
    libgcc-s1 libvulkan1 libx11-xcb1 libxcursor1 libxi6 libxkbcommon-x11-0 \
    libxrandr2 mesa-vulkan-drivers zenity \
    && rm -rf /var/lib/apt/lists/*

COPY --from=build /src/target/release/anastl /opt/anastl/anastl
WORKDIR /saida
ENV GDK_BACKEND=x11
USER 65534:65534
ENTRYPOINT ["/opt/anastl/anastl"]
