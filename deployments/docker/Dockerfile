# syntax=docker/dockerfile:1.7
#
# Jafari Maps: the server, the web application, the `jmaps` tool and Data Hub.
#
#   docker build -f deployments/docker/Dockerfile -t jafari-maps:0.3.0 .
#
# The image starts the server. Data Hub is the other program in it:
#   docker run --entrypoint jmaps-hub jafari-maps:0.3.0 --help
#
# Map data is not in the image: it is built separately, is much larger and has
# its own license (ODbL). Mount it at /var/lib/jafari-maps/data.

FROM node:24-trixie-slim AS node

FROM rust:1.100-trixie AS tools
COPY --from=node /usr/local/bin/node /usr/local/bin/node
COPY --from=node /usr/local/lib/node_modules /usr/local/lib/node_modules
RUN ln -s ../lib/node_modules/corepack/dist/corepack.js /usr/local/bin/corepack && corepack enable pnpm
# The compiler of the image, not one more copy of it with the components for
# development that rust-toolchain.toml asks for.
ENV COREPACK_ENABLE_DOWNLOAD_PROMPT=0 CI=1 RUSTUP_TOOLCHAIN=$RUST_VERSION
RUN rustup target add wasm32-unknown-unknown

FROM tools AS build
# Fewer compilers at once for a small machine; as many as there are cores without it.
ARG CARGO_BUILD_JOBS
WORKDIR /src
COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    --mount=type=cache,target=/pnpm-store \
    cargo build --release --locked -p jmaps -p datahub \
 && cp target/release/jmaps target/release/jmaps-hub /usr/local/bin/ \
 && pnpm install --frozen-lockfile --store-dir /pnpm-store \
 && pnpm --filter @jafari/maps build \
 && pnpm --filter ./apps/web build \
 && SOURCE_DATE_EPOCH=0 npm_config_store_dir=/pnpm-store python3 deployments/sbom.py /sbom

FROM debian:trixie-slim
ARG VERSION=0.3.0
LABEL org.opencontainers.image.title="Jafari Maps" \
      org.opencontainers.image.description="Self-hosted maps, search and routing" \
      org.opencontainers.image.version="${VERSION}" \
      org.opencontainers.image.licenses="Apache-2.0"
RUN groupadd --gid 10001 jafari \
 && useradd --uid 10001 --gid 10001 --no-log-init --shell /usr/sbin/nologin --no-create-home jafari \
 && install -d -o 10001 -g 10001 -m 0755 /var/lib/jafari-maps /var/lib/jafari-maps/data \
 && install -d -o 10001 -g 10001 -m 0700 /var/lib/jafari-maps/state /var/lib/jafari-maps/hub
COPY --from=build /usr/local/bin/jmaps /usr/local/bin/jmaps-hub /usr/local/bin/
COPY --from=build /src/apps/web/dist /usr/share/jafari-maps/web
COPY --from=build /sbom/THIRD-PARTY-LICENSES.txt /usr/share/doc/jafari-maps/
COPY LICENSE NOTICE packages/maps-sdk/Inter-OFL.txt /usr/share/doc/jafari-maps/
# The authorities of the public Internet: without them every https source is
# refused. The slim image has none. An internal one is added by JMAPS_INTERNAL_CA.
COPY --from=build /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/ca-certificates.crt
COPY --from=build /usr/share/doc/ca-certificates/copyright /usr/share/doc/ca-certificates/copyright

# Numeric, so Kubernetes can verify runAsNonRoot.
USER 10001:10001
ENV JMAPS_DATA=/var/lib/jafari-maps/data \
    JMAPS_STATE=/var/lib/jafari-maps/state \
    JMAPS_WEB=/usr/share/jafari-maps/web \
    JMAPS_LISTEN=0.0.0.0:9200 \
    JMAPS_HUB_DIR=/var/lib/jafari-maps/hub \
    JMAPS_HUB_LISTEN=0.0.0.0:9240 \
    JMAPS_LOG_JSON=true
VOLUME ["/var/lib/jafari-maps/state"]
EXPOSE 9200
# The image has no curl; bash speaks enough HTTP for a readiness check.
HEALTHCHECK --interval=10s --timeout=3s --start-period=60s \
  CMD ["bash", "-c", "exec 3<>/dev/tcp/127.0.0.1/9200 && printf 'GET /readyz HTTP/1.0\\r\\n\\r\\n' >&3 && head -1 <&3 | grep -q ' 200'"]
ENTRYPOINT ["/usr/local/bin/jmaps"]
CMD ["serve"]
