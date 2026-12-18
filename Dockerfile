# Build and test a static (musl) binary.
FROM rust:1.100.1-alpine3.25 AS build
WORKDIR /src

# Compile dependencies in their own layer (cached until Cargo.toml/Cargo.lock
# change), so code-only changes rebuild quickly on the host.
COPY Cargo.toml Cargo.lock ./
RUN mkdir src tests \
    && echo 'fn main() {}' > src/main.rs \
    && touch src/lib.rs \
    && cargo build --release --locked \
    && cargo test --release --locked --no-run \
    && rm -rf src tests

COPY src src
COPY tests tests
# Bump mtimes so cargo rebuilds the crate instead of reusing the stub above.
RUN touch src/main.rs src/lib.rs \
    && cargo test --release --locked \
    && cargo build --release --locked

# Runtime: the binary and the UI files only. No shell, package manager or libc.
FROM scratch
COPY --from=build /src/target/release/file-host /file-host
COPY static /app/static
# Default background and folder logos; Compose mounts ./images over these.
COPY images /app/images
USER 65534:65534
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 \
    CMD ["/file-host", "healthcheck"]
ENTRYPOINT ["/file-host"]
