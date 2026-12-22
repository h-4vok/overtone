# Overtone engineering

Use English throughout. Keep a single resident recording session and one IPC contract. Never process private recordings as test fixtures. Run the isolated audio tests and use a reserved playback endpoint for opt-in loopback tests.

Follow the [Rust Style Guide](https://doc.rust-lang.org/style-guide/) with rustfmt and Clippy. The TypeScript rules draw on [Google's TypeScript style guide](https://google.github.io/styleguide/tsguide.html) for constant bindings, explicit type imports, strict equality, and avoiding unsafe assertions. Use TypeScript strict mode, typescript-eslint, React Hooks checks, EditorConfig and Prettier. The checked-in configuration defines the enforced subset.

Run `bun run check` before packaging. Keep 98% minimum line coverage for Rust and for the UI. Do not exclude production code to make a threshold pass. Validate the app with its installed sibling CLI before publishing a release.
