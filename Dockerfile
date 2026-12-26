# Multi-stage Headless Docker images for Bary (`bary-lite` pure CPU & `bary` Vulkan/Lavapipe/NVIDIA GPU)
# Build examples:
#   docker build --target bary-lite -t bary-lab/bary-lite:latest .
#   docker build --target bary      -t bary-lab/bary:latest .
# Run with NVIDIA GPU:
#   docker run --rm --gpus all -e NVIDIA_DRIVER_CAPABILITIES=compute,graphics,utility bary-lab/bary:latest run -f /work/scene.bary
# Run on CPU-only Linux host (auto-falls back cleanly to Mesa Lavapipe / CPU Studio Rasterizer):
#   docker run --rm bary-lab/bary:latest eval /work/scene.glb --json

FROM rust:1-bookworm AS builder
WORKDIR /src

RUN apt-get update && apt-get install -y --no-install-recommends \
    pkg-config \
    libvulkan-dev \
    && rm -rf /var/lib/apt/lists/*

COPY Cargo.toml Cargo.lock ./
COPY crates ./crates

RUN cargo build --profile release-lite -p bary-mcp --no-default-features --bin bary-lite \
 && cargo build --profile release-lite -p bary-mcp --no-default-features --features gpu,http --bin bary

# -----------------------------------------------------------------------------
# Target 1: `bary-lite` (~2.2 MiB pure-CPU CAD/CSG/Bary-Pipe/STL/3MF/SVG/MCP)
# -----------------------------------------------------------------------------
FROM debian:bookworm-slim AS bary-lite
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/*
COPY --from=builder /src/target/release-lite/bary-lite /usr/local/bin/bary-lite
WORKDIR /work
ENTRYPOINT ["/usr/local/bin/bary-lite"]
CMD ["mcp"]

# -----------------------------------------------------------------------------
# Target 2: `bary` (Headless Vulkan GPU Path Tracer + NVIDIA ICD + Lavapipe CPU fallback)
# -----------------------------------------------------------------------------
FROM debian:bookworm-slim AS bary
RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates \
    libvulkan1 \
    mesa-vulkan-drivers \
    vulkan-tools \
    && rm -rf /var/lib/apt/lists/*
COPY --from=builder /src/target/release-lite/bary /usr/local/bin/bary
COPY --from=builder /src/target/release-lite/bary-lite /usr/local/bin/bary-lite
ENV WGPU_BACKEND=vulkan
WORKDIR /work
EXPOSE 3721
ENTRYPOINT ["/usr/local/bin/bary"]
CMD ["mcp"]
