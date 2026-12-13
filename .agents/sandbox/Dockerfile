FROM openfga/cli@sha256:7a7f9fb0a27a788a0fa7907eb5fc751c3134ca0776245578308e011606b61091 AS fga
FROM rust@sha256:a339861ae23e9abb272cea45dfafde21760d2ce6577a70f8a926153677902663
RUN rustup component add rustfmt clippy
COPY --from=fga /fga /usr/local/bin/fga
ENV CARGO_TARGET_DIR=/cache/target CARGO_TERM_COLOR=never
WORKDIR /work
