# Nock Miner GUI

A simple cross-platform desktop interface for running the Nockchain miner.

## Build

```bash
# from workspace root
cargo build -p nock-miner-gui --release
```

## Run

- Ensure the `nockchain` binary is built and available in your `PATH` (or install it).
  - You can build it from this workspace:
    ```bash
    cargo build -p nockchain --release
    export PATH="$PWD/target/release:$PATH"
    ```
- Then run the GUI:
  ```bash
  cargo run -p nock-miner-gui
  ```

## Features
- Configure mining pubkey or advanced key specs
- Choose number of threads (auto-detect available)
- Toggle fakenet, configure gRPC address and libp2p bind address
- Start/Stop the miner; tail basic stdout/stderr output

## Packaging
You can package the built binary from `target/release/nock-miner-gui` and distribute as a downloadable application.

For Linux desktop integration, you can add a `.desktop` file and icon; for macOS/Windows, consider using platform-specific bundlers.
