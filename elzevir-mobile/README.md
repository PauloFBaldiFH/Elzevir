# Elzevir on the phone

A small app for the library's staff. It opens the library's own Elzevir pages,
reads barcodes with the camera, sends photographs of covers, and keeps inventory
readings on the phone until the server confirms them. What it does and what it
asks of the server is in the
[specification](../docs/specs/interface/phone-app.md).

**State:** a draft. The server does not have the three staff routes yet, so
finding an item, sending a cover and sending the inventory answer "this Elzevir
server does not offer this to the app yet". Opening the pages works today.

This folder is a Cargo workspace of its own. The builds of Elzevir ignore it.

## What to install

- Rust (the version comes from `rust-toolchain.toml`) with the WebAssembly
  target: `rustup target add wasm32-unknown-unknown`
- `cargo install --locked trunk tauri-cli`
- For Android: Android Studio with the SDK, the NDK and the command-line tools,
  `ANDROID_HOME` and `NDK_HOME` set, and
  `rustup target add aarch64-linux-android`

## Try it on a computer

```sh
cd elzevir-mobile
cargo tauri dev
```

The camera button works where the system's web view allows a camera (Windows
does). Elsewhere, type the codes.

## Try it on an Android phone

Once, to make the Android project and its icons (they stay out of git):

```sh
cargo tauri android init
cargo tauri icon ../desktop/icons/icon.png
```

Then, with the phone connected by USB and USB debugging on:

```sh
cargo tauri android dev
```

Or build a file to install, and copy it to the phone:

```sh
cargo tauri android build --debug --apk --target aarch64
```

Use `--debug` for a server at an `http://` address. Android refuses to open
unencrypted pages in a release build, which needs `https://`.

On Android 17 or later, an app reaches the library's own network only with
permission, and this one does not ask for it yet. If the connection test gets no
answer, open the phone's settings for the app and allow "Nearby devices". A
release build does not even declare that permission.

## Checks

```sh
trunk build --release
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo clippy -p elzevir-mobile-ui --target wasm32-unknown-unknown --locked -- -D warnings
cargo test --workspace --locked
node ../e2e/phone-app.mjs dist
```

`trunk build` comes first: the app's own build reads what it makes. The last one needs `npm install` in `e2e/`. It drives the screens in a browser
with a film of barcodes in the place of the camera.
