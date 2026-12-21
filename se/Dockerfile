# The standalone SE search server. Build from the Cascade repository root, because SE is a member of the workspace.
# Cascade's workspace points at the repositories next to it, so those come in as named contexts:
#
#   docker build --build-context extras=../Libs --build-context git=../Git --build-context net=../Netwrd --build-context studio=../Studio --build-context lwlaf=../LwLaF --build-context inference=../Cascade-Engine --build-context minis=../Minis --build-context nrl=../Nrl --build-context mediaplumber=../Mediaplumber -f se/Dockerfile -t se .
#   docker run -p 8080:8080 -v se-data:/data se
#
# Then open http://localhost:8080. See se/README.md for every setting.

FROM rust:1-bookworm AS build
WORKDIR /src
COPY --from=extras . /src/Libs
COPY --from=git . /src/Git
COPY --from=net . /src/Netwrd
COPY --from=studio . /src/Studio
COPY --from=lwlaf . /src/LwLaF
COPY --from=inference . /src/Cascade-Engine
COPY --from=minis . /src/Minis
COPY --from=nrl . /src/Nrl
COPY --from=mediaplumber . /src/Mediaplumber
COPY . /src/Cascade
WORKDIR /src/Cascade
RUN cargo build --release --locked -p se --bin se

FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --home-dir /data --shell /usr/sbin/nologin se \
    && mkdir -p /data \
    && chown se /data
COPY --from=build /src/Cascade/target/release/se /usr/local/bin/se
USER se
# Inside the container SE listens on every interface; publish the port only where you want it reachable.
ENV SE_LISTEN=0.0.0.0:8080 \
    SE_DATA=/data
VOLUME /data
EXPOSE 8080
ENTRYPOINT ["/usr/local/bin/se"]
