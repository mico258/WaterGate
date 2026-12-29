FROM rust:1-slim AS build
WORKDIR /app
COPY Cargo.toml Cargo.lock ./
COPY src ./src
RUN cargo build --release --locked

FROM gcr.io/distroless/cc-debian12
COPY --from=build /app/target/release/watergate /usr/local/bin/watergate
ENV GATEWAY_CONFIG=/etc/gateway/config.yaml
EXPOSE 8080
ENTRYPOINT ["/usr/local/bin/watergate"]
