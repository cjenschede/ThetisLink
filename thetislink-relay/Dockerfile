# SPDX-License-Identifier: GPL-2.0-or-later
FROM rust:1.93.1-bookworm AS build
WORKDIR /src
# The lock is the workspace's, pruned to this crate, so the image is built from the
# versions that were updated and audited there; --locked refuses to build otherwise.
COPY Cargo.toml Cargo.lock ./
COPY src ./src
RUN cargo build --release --locked

FROM debian:bookworm-20261123-slim
# The base is not rebuilt for every package that is repaired. Set this to today to get
# the repaired packages at the next build (a build reuses the layer otherwise).
ARG PACKAGES_AS_OF=2026-12-16
RUN echo "packages as of $PACKAGES_AS_OF" && apt-get update && apt-get -y upgrade && rm -rf /var/lib/apt/lists/*
COPY --from=build /src/target/release/thetislink-relay /usr/local/bin/thetislink-relay
EXPOSE 18080
ENTRYPOINT ["thetislink-relay"]
CMD ["--listen", "0.0.0.0:18080"]
