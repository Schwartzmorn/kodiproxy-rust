# Building for Raspberry Pi OS 64-bit

The Raspberry Pi 4 64-bit build targets `aarch64-unknown-linux-gnu`. It uses
`cross` and Docker to provide Debian Trixie ARM64 development libraries,
including libCEC 7, D-Bus, and SQLite while building on your workstation.

Install Rust and a container engine supported by `cross` (Docker or Podman),
then install `cross` once:

```sh
cargo install cross --locked
```

From the repository root, run:

```sh
./build-raspbian64.sh
```

The executable is written to
`target/aarch64-unknown-linux-gnu/release/kodiproxy`. Copy it to the Pi and
install the matching runtime libraries there (`libcec7`, `libdbus-1-3`, and
`libsqlite3-0`). The build requires Docker to download/build the cross image on
its first run. If the Docker image was built before this Trixie configuration,
`cross` will rebuild it from the updated Dockerfile on the next run.