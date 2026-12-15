FROM rust:1.85-slim

RUN rustup target add wasm32-unknown-unknown

WORKDIR /workspace
COPY . .

# Zero third-party dependencies: build and verify completely offline.
RUN cargo test --all-features --offline \
    && cargo build --target wasm32-unknown-unknown --offline \
    && cargo build --release --bin ldlt-sql --offline

ENTRYPOINT ["/workspace/target/release/ldlt-sql"]
