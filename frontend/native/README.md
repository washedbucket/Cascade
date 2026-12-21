# Cascade native

The Cascade app drawn with [Nrl](../../../Nrl) instead of a web view. This is where the desktop interface moves
screen by screen; the chat comes first. Replies come from the same harness the desktop app uses, in-process.

```sh
cargo run -p cascade-native            # opens the window
cargo run -p cascade-native -- --png chat.png   # draws one frame to a file
```

License: BSD 3-Clause, see [LICENSE.md](../../LICENSE.md).
