# T082 · Frozen legacy parity · 2026-11-29

From `rust/` at `f695f1e`, all three commands exited 0.

```sh
python3 tests/fixtures/generate_legacy_reference.py
sha256sum tests/fixtures/legacy_reference.json
cargo test --offline --locked --all-features --target x86_64-unknown-linux-gnu --test animation_golden --test monitor_selection
```

The generator printed `PASS: immutable fixture matches pinned master and deterministic binary32 approximation generator`. It read source via `git show` from `ec1af8f8d26061958a19e19e1f66c8c3a41c9f0d` and checked the fixture byte for byte.

| Input | SHA-256 |
| --- | --- |
| `YUAUY_Wallpaper/Form1.cs` | `f4522420190da27838450462dea0b894fcf00848f9b1ab278d1be345d7b3bc7e` |
| `YUAUY_Wallpaper/Image/ImagePicker.cs` | `5bed974efdc9babc837be9af21e51900588ce90d58b4594420b55d03b68c2bb7` |
| `rust/tests/fixtures/legacy_reference.json` | `a16bcf7f4d5792bafd1414626e8639f73cdbb2213514d66fdeae20e7bf39532b` |

**PASS** for the frozen scope. Animation 5/5 covered 14 direct samples, phase boundaries, transforms and masks, five geometry cases, negative origins, 34 original elapsed-time ticks and the final wait at 1,360 ms. Monitor 3/3 covered the fixture's area-weighted draws and stable-ID scene retention across topology changes. Tests use absolute tolerances of `2e-7` for the golden curve/scale vectors, `2e-5` pixels for translation and `4e-6` degrees for rotation. Phase, alpha, integer geometry and historical ticks are exact. The opening choreography and queue rollover changes are the approved Rust behavior. [Source audit](../reference-audit.md) · [Deterministic render core](us1-render-core.md).

**SKIPPED** for actual .NET `MathF.Cosh` comparison and live GDI+/D3D11 pixel placement, clipping and monitor parity. The frozen numeric results are independently rounded Python binary32 approximations. T044 and the native parity gate remain open.

`git diff --exit-code f695f1e -- '*.cs' DXtest Wallpaper2 YUAUY_Wallpaper YUAUY_Wallpaper.sln rust/tests/fixtures/legacy_reference.json` exited 0. The local and remote-tracking `master` refs resolve to the pinned source commit. `refs/remotes/origin/directx_build` resolves to `d6947be045d89a6aeea190eff4ad0ffe3861a9c7`. The worktree stayed at `f695f1e`.
