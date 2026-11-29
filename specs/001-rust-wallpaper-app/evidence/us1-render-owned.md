# Application-owned D3D11 renderer development

This work covers the owned-surface development scope of T038, T039, T041, and T050 at base `94e01b7`. The legacy reference is C# `master` at `ec1af8f8` and the checked-in `rust/tests/fixtures/legacy_reference.json`. The renderer uses the existing legacy sizing, transforms, masks, elapsed-time samples, and committed transform. Startup consumes the existing seeded layer iterator.

## Surface and frame lifecycle

- `OwnedRenderer::hidden` creates a fixed-size, thread-affine, hidden top-level window and a feature-level 11.0 device. The caller explicitly selects hardware or WARP. Each surface owns its device, render target, and two-buffer RGBA8 DXGI flip-discard swap chain. The constructor has no HWND input.
- `upload` accepts a WIC-compatible `DecodedImage`, validates dimensions and row layout, and repacks straight RGBA as premultiplied RGBA before filtering. The pipeline uses immutable textures, a dynamic vertex buffer, a linear-clamp sampler, and source-over blending in UNORM. The white frame under each main photo composites transparent pixels over white. An output-sized viewport and scissor clip the quads. Rotation and scale operate on the frame and image together, with the alpha mask following the old photo's transform.
- A scene may start with caller-retained background layers. The animated legacy layers are appended in original draw order. The final frame uses the committed old placement under the new centered photo. The renderer does not store or flatten slideshow history. Startup tiles use centered cover UVs and are drawn before the framed main photo. The test driver presents a main-only scene, waits through the startup lead, then schedules the slide frames on the same elapsed clock.
- `schedule`, `next_deadline`, and `present_if_due` allow the owner to arm a timer or sleep. Scene construction and drawing happen only when eligible. Each successful `Present(1, 0)` call is timed at submission for `FramePacer`. The default cap is 120 FPS and the caller supplies the refresh rate. A successful final frame clears the request. Hidden-window occlusion has its own return value and advances the pacing deadline.
- On native failure, the renderer reports the operation and HRESULT. Device-loss errors also carry the removed reason when available. The owner can drop and recreate the surface and re-upload its pictures. Old-device textures are rejected by the new renderer. Native resources use COM RAII, and the renderer clears context bindings before dropping the swap chain and destroying its own window.

## Test log

Rust 1.99.1. Build products and the full Linux-suite and cross-Clippy logs are under the worktree's ignored `rust/target` directory. Commands ran from the worktree root with the following build settings.

```sh
export CARGO_TARGET_DIR="$PWD/rust/target"
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=0

cargo test --manifest-path rust/Cargo.toml --offline --target x86_64-unknown-linux-gnu --test owned_render_scene
cargo test --manifest-path rust/Cargo.toml --offline --target x86_64-unknown-linux-gnu --all-targets --all-features
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --offline --target x86_64-pc-windows-msvc --all-targets --all-features -- -D warnings
git diff --check
python3 rust/tests/fixtures/generate_legacy_reference.py
```

| Check | Observed output |
| --- | --- |
| Initial scene test run (red) | `error[E0432]: unresolved import yuauy_wallpaper::render::scene`. |
| Scene test run during implementation (red) | `3 passed; 1 failed`. The phase-order case then exposed a second geometry issue. An early white reveal fell entirely above the output and was being removed by CPU culling. Legacy layers now preserve phase order and defer clipping to the rasterizer. |
| Scene test run (green) | `4 passed; 0 failed`. Golden phase order, integer placement and mask edges, committed rotation/scale, startup order, both cover crop axes, and UVs at the output boundary. |
| Full offline Linux suite | `140 passed; 0 failed; 0 ignored` across targets. Includes the new premultiplied RGBA/stride test and the existing animation, startup, pacing, and queue tests. |
| Formatting and diff whitespace | PASS. |
| MSVC Clippy | `Finished dev profile [unoptimized]` with `-D warnings`. The Windows renderer and ignored native tests were type-checked. |
| Local commit | Staging could not create the worktree index lock on the read-only Git metadata mount. Changes remain in the requested worktree. |
| Frozen fixture | `PASS: immutable fixture matches pinned master and deterministic binary32 approximation generator`. |

## Pending Windows acceptance

Run the opt-in tests locally on Windows from the checkout. They create their own hidden windows and use staging-buffer readback to check actual WIC texture sampling, premultiplied alpha, white borders, legacy reveal and darkening, and the startup crop and layer order. They also exercise the sleep-driven startup and `Present(1, 0)` path.

```powershell
cargo test --manifest-path rust/Cargo.toml --offline --target x86_64-pc-windows-msvc --lib owned_renderer_warp -- --ignored --nocapture
cargo test --manifest-path rust/Cargo.toml --offline --target x86_64-pc-windows-msvc --lib owned_renderer_hardware -- --ignored --nocapture
```

Both native runs are pending. Hidden-window return codes and staging readback cannot establish physical VSync or visible desktop composition. Native device-loss/recreation, visible GDI+ pixel comparison, physical and mixed-refresh pacing, and production scheduler/desktop acceptance remain open. The shader uses D3D11 linear filtering. The geometry and animation sampling are fixture-checked, while pixel equivalence to GDI+ filtering is unmeasured.
