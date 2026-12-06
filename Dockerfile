FROM docker.io/library/rust:1.96-bookworm AS build
ARG FEATURES=""
WORKDIR /src
COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked --bin waity --bin waity-rcon ${FEATURES:+--features $FEATURES} \
    && install -Dt /out target/release/waity target/release/waity-rcon

FROM docker.io/library/eclipse-temurin:25-jre
RUN apt-get update \
    && apt-get install -y --no-install-recommends curl ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && groupmod -n waity ubuntu && usermod -l waity -d /home/waity -m ubuntu \
    && install -d -o 1000 -g 1000 /data
COPY --from=build /out/ /usr/local/bin/
COPY --chmod=755 <<'EOF' /opt/waity/start.sh
#!/bin/sh
cd "$(dirname "$0")"
exec java $JAVA_OPTS -jar paper.jar --nogui
EOF
USER 1000:1000
WORKDIR /data
ENTRYPOINT ["waity"]
